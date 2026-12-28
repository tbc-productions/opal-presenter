//! Drawing layered themes (M3).
//!
//! A theme slide is drawn in two parts, so a transition between two slides
//! of the same theme leaves the background still:
//!
//! - the **backdrop**: the theme's background colour and every layer below
//!   the first one that holds text (background images, shapes, overlays).
//!   Slides that share a backdrop share one [`Slide`] for it, so the output
//!   caches it once and the compositor sees the same picture on both sides
//!   of a transition;
//! - the **foreground**: the text layer and everything above it.
//!
//! Both are ordinary [`Slide`]s carrying a [`SlideTheme`], so the slide
//! cache keys them by content and output size like any other slide. Each is
//! laid out at the size it is drawn ([`opal_model::theme::lay_out`]), so
//! per-aspect layouts, anchors and relative units come out right on every
//! screen shape.
//!
//! Filters on backdrop layers are applied to the whole backdrop once, when
//! it is cached ([`SlideTheme::filters`]). Filters on foreground layers are
//! not drawn yet, and video layers draw nothing until media playback (M5);
//! both are listed in the theme format's notes.
//!
//! [`build_deck`] turns a resolved item into theme slides: it applies the
//! theme's style overrides, splits slides at optional breaks before
//! shrinking, shares one text size across the item when the theme asks,
//! and numbers the slides.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

use opal_model::style::{StyleLookup, StyleSources};
use opal_model::text::{Caps as ModelCaps, TextPosition};
use opal_model::theme::layout::{
    LayerContent, ResolvedFilter, ResolvedMedia, ResolvedPaint, ResolvedShape, ResolvedText,
};
use opal_model::theme::{Align, FilterType, VerticalAlign as ModelVertical};
use opal_model::theme::{
    Blend, Canvas, FitMode as ModelFit, Footer, FooterText, Placeholder, ResolvedLayer,
    ResolvedTheme, SafeArea, ShapeKind, Size, Target, Theme, ThemeContent, ThemeOverrides,
    ThemeSource, lay_out,
};
use opal_model::{AssetRef, Item, ItemId, Kind, ResolvedSlide, SectionId};
use vello::Scene;
use vello::kurbo::{Affine, Ellipse, Line, Rect, RoundedRect, Shape, Stroke};
use vello::peniko::{
    BlendMode, Blob, Brush, Color, Compose, Fill, Gradient, ImageAlphaType, ImageBrush, ImageData,
    ImageFormat, Mix,
};

use crate::caps::Caps;
use crate::content::SlideLook;
use crate::filter::{Filter, FilterChain};
use crate::fit::{FitMode, FitSpec, SizeGroup, TextFrame, VerticalAlign};
use crate::fonts::FontScope;
use crate::slide::{
    Rgba, Script, SecondaryStyle, ShadowStyle, Slide, SlideStyle, TextAlign, TextBlock,
};
use crate::text::{TextLayout, draw_text};

/// Where a theme's files (images, fonts) come from: usually the library's
/// asset store.
pub trait AssetSource: Send + Sync + fmt::Debug {
    /// The bytes of `asset`, or `None` if it is not available.
    fn read(&self, asset: &AssetRef) -> Option<Arc<Vec<u8>>>;
}

/// No files at all: images and embedded fonts are left out.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoAssets;

impl AssetSource for NoAssets {
    fn read(&self, _asset: &AssetRef) -> Option<Arc<Vec<u8>>> {
        None
    }
}

/// One picture, whatever is asked for: the church logo.
#[derive(Debug, Clone)]
struct OneAsset(Arc<Vec<u8>>);

impl AssetSource for OneAsset {
    fn read(&self, _asset: &AssetRef) -> Option<Arc<Vec<u8>>> {
        Some(self.0.clone())
    }
}

/// The church logo filling the screen as `fit` says, on `background`
/// where it doesn't cover it, for outputs blanked to the logo. `hash` is the picture's BLAKE3 hash (64
/// hex digits), which keys the caches, so a new logo is never mistaken for
/// the old one.
#[must_use]
pub fn logo_slide(
    hash: &str,
    bytes: Arc<Vec<u8>>,
    safe: SafeArea,
    fit: opal_model::theme::MediaFit,
    background: &str,
) -> Slide {
    let theme = ThemeSpec::new(
        None,
        "Logo",
        ThemeContent::logo(AssetRef::blake3(hash), fit, background),
        ThemeSource::Builtin,
        Arc::new(OneAsset(bytes)),
    );
    let target = Arc::new(ThemeTarget {
        safe,
        ..ThemeTarget::default()
    });
    Slide {
        theme: Some(SlideTheme::new(theme, target, ThemePart::Backdrop)),
        ..Slide::default()
    }
}

/// A screen's number over whatever it shows, for telling screens apart:
/// in a square in the middle, or (`whole`) filling a window that is only
/// the square.
#[must_use]
pub fn screen_number_slide(number: usize, whole: bool) -> Slide {
    let theme = ThemeSpec::new(
        None,
        "Screen number",
        ThemeContent::screen_number(&number.to_string(), whole),
        ThemeSource::Builtin,
        Arc::new(NoAssets),
    );
    Slide {
        theme: Some(SlideTheme::new(
            theme,
            Arc::new(ThemeTarget::default()),
            ThemePart::Overlay,
        )),
        ..Slide::default()
    }
}

/// A library folder's asset store: `assets/<first two hex digits>/<hash>.<ext>`.
#[derive(Debug, Clone)]
pub struct FolderAssets {
    root: PathBuf,
}

impl FolderAssets {
    /// The files of the library at `root` (or a folder of files named by
    /// hash).
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl FolderAssets {
    /// Where `asset` is: where the open library last found it
    /// ([`opal_model::asset::locations`]), or, in a folder of files named
    /// by hash (such as the cache of a presentation's pictures),
    /// `assets/<first two hex digits>/<hash>.<ext>`.
    #[must_use]
    pub fn path(&self, asset: &AssetRef) -> Option<PathBuf> {
        let hash = asset.hash()?;
        if let Some(found) = opal_model::asset::locations::lookup(&self.root, hash) {
            let mut path = self.root.clone();
            path.extend(found.split('/'));
            if path.is_file() {
                return Some(path);
            }
        }
        let folder = self.root.join("assets").join(hash.get(..2)?);
        let entry = std::fs::read_dir(&folder).ok()?.flatten().find(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name == hash || name.split_once('.').is_some_and(|(stem, _)| stem == hash)
        })?;
        Some(entry.path())
    }
}

impl AssetSource for FolderAssets {
    fn read(&self, asset: &AssetRef) -> Option<Arc<Vec<u8>>> {
        std::fs::read(self.path(asset)?).ok().map(Arc::new)
    }
}

/// A theme, ready to draw: its content, where it came from and where its
/// files are.
pub struct ThemeSpec {
    /// The theme item's id; `None` for Opal's built-in theme.
    pub id: Option<ItemId>,
    /// Its title.
    pub title: String,
    /// The theme itself.
    pub content: ThemeContent,
    /// Which rule chose it.
    pub source: ThemeSource,
    /// Where its images and fonts come from.
    pub assets: Arc<dyn AssetSource>,
    key: u64,
}

impl fmt::Debug for ThemeSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ThemeSpec")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl ThemeSpec {
    /// A theme with its files in `assets`.
    #[must_use]
    pub fn new(
        id: Option<ItemId>,
        title: impl Into<String>,
        content: ThemeContent,
        source: ThemeSource,
        assets: Arc<dyn AssetSource>,
    ) -> Arc<Self> {
        let title = title.into();
        let mut hasher = DefaultHasher::new();
        id.hash(&mut hasher);
        serde_json::to_vec(&content)
            .unwrap_or_default()
            .hash(&mut hasher);
        Arc::new(Self {
            id,
            title,
            content,
            source,
            assets,
            key: hasher.finish(),
        })
    }

    /// A theme item, or `None` if `item` is not a theme.
    #[must_use]
    pub fn from_item(
        item: &Item,
        source: ThemeSource,
        assets: Arc<dyn AssetSource>,
    ) -> Option<Arc<Self>> {
        let theme = Theme::from_item(item)?;
        Some(Self::new(
            theme.id,
            theme.title,
            theme.content.clone(),
            source,
            assets,
        ))
    }

    /// Opal's built-in theme, for items with none.
    #[must_use]
    pub fn builtin() -> Arc<Self> {
        Self::builtin_with(Arc::new(NoAssets))
    }

    /// Opal's built-in theme, finding the pictures and fonts an item sets
    /// itself (a slide's own picture background) in `assets`.
    #[must_use]
    pub fn builtin_with(assets: Arc<dyn AssetSource>) -> Arc<Self> {
        Self::new(
            None,
            "Opal",
            ThemeContent::basic(),
            ThemeSource::Builtin,
            assets,
        )
    }

    /// A stable hash of the theme's content.
    #[must_use]
    pub fn key(&self) -> u64 {
        self.key
    }

    fn theme(&self) -> Theme<'_> {
        Theme {
            id: self.id,
            title: &self.title,
            content: &self.content,
            source: self.source,
        }
    }

    /// The font scope the theme's embedded fonts live in.
    #[must_use]
    pub fn font_scope(&self) -> FontScope {
        FontScope(self.key)
    }
}

/// What a theme is drawn for: the item, which slide, and what fills the
/// title, footer and slide-number placeholders.
#[derive(Debug, Clone, Default)]
pub struct ThemeTarget {
    /// The item's kind, for choosing a master.
    pub kind: Option<Kind>,
    /// The item's changes to the theme.
    pub overrides: Option<ThemeOverrides>,
    /// The section the slide comes from.
    pub section: Option<SectionId>,
    /// The slide's index within its section.
    pub slide: Option<usize>,
    /// What the copyright footer shows.
    pub footer: Option<Footer>,
    /// The item's title.
    pub title: String,
    /// The slide's number and the item's count, from 1.
    pub number: Option<(usize, usize)>,
    /// The output's safe area.
    pub safe: SafeArea,
    /// What a `clock` placeholder shows (a stage display's time of day).
    pub clock: Option<String>,
    /// A song's cover slide, drawn with the theme's cover master.
    pub cover: bool,
}

impl ThemeTarget {
    /// The theme as it is, with no item (the theme editor's preview).
    #[must_use]
    pub fn theme_only() -> Self {
        Self::default()
    }

    /// `item` as a whole, with the church's CCLI licence number for the
    /// footer.
    #[must_use]
    pub fn item(item: &Item, licence: Option<&str>) -> Self {
        let target = Target::item(item).with_ccli_licence(licence);
        Self {
            kind: target.kind,
            overrides: target.overrides.cloned(),
            footer: target.footer,
            title: item.title.clone(),
            ..Self::default()
        }
    }

    /// The computer's footer template, for `copyright` placeholders
    /// without their own (empty for Opal's standard footer).
    #[must_use]
    pub fn with_footer_template(mut self, template: Option<&str>) -> Self {
        self.footer = self.footer.map(|f| f.with_template(template));
        self
    }

    /// One slide of the item.
    #[must_use]
    pub fn slide(mut self, section: &SectionId, index: usize) -> Self {
        self.section = Some(section.clone());
        self.slide = Some(index);
        self.cover = opal_model::cover::is_cover(section);
        self
    }

    fn target(&self) -> Target<'_> {
        Target {
            kind: self.kind.clone(),
            overrides: self.overrides.as_ref(),
            section: self.section.as_ref(),
            slide: self.slide,
            footer: self.footer.clone(),
            cover: self.cover,
        }
    }

    fn key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        format!("{self:?}").hash(&mut hasher);
        hasher.finish()
    }

    /// The part of the key that can change the backdrop: everything but the
    /// slide's text, title, footer and number.
    fn backdrop_key(&self) -> u64 {
        // The section and slide count only when the item changes the theme
        // for them; otherwise every slide shares one backdrop.
        let section = self
            .overrides
            .as_ref()
            .zip(self.section.as_ref())
            .and_then(|(overrides, section)| overrides.sections.get(section).map(|s| (section, s)));
        let slide = section.zip(self.slide).and_then(|((_, changes), index)| {
            changes
                .slides
                .contains_key(&index.to_string())
                .then_some(index)
        });
        let mut hasher = DefaultHasher::new();
        format!(
            "{:?}{:?}{:?}{:?}{:?}{}",
            self.kind,
            self.overrides,
            section.map(|(id, _)| id),
            slide,
            self.safe,
            self.cover
        )
        .hash(&mut hasher);
        hasher.finish()
    }
}

/// Which part of a theme slide a [`Slide`] draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThemePart {
    /// The background colour and the layers below the text.
    Backdrop,
    /// The text layer and everything above it.
    Foreground,
    /// Every layer, with no background colour: drawn over the slide (an
    /// alert).
    Overlay,
    /// Every layer above the theme's background video, with no background
    /// colour: drawn over the video while it plays.
    OverVideo,
    /// Every layer above the theme's animated gradient background, with no
    /// background colour: drawn over the gradient while it animates.
    OverGradient,
    /// The footer (the copyright layers above the backdrop) alone, drawn
    /// over a transition rather than taking part in it.
    Footer,
    /// The background colour and every layer but text: the slide's artwork,
    /// for a presentation file that keeps the words as text of its own.
    Artwork,
}

/// A slide's theme: what to lay out and which part to draw.
#[derive(Clone, Debug)]
pub struct SlideTheme {
    /// The theme.
    pub theme: Arc<ThemeSpec>,
    /// The item and slide it is drawn for.
    pub target: Arc<ThemeTarget>,
    /// Which part this slide draws.
    pub part: ThemePart,
    /// Backdrop only: the backdrop layers' filters, applied to the whole
    /// backdrop when it is cached. Lengths are fractions of the output
    /// height.
    pub filters: FilterChain,
    /// Foreground and over-video: the footer is drawn apart (by a
    /// [`ThemePart::Footer`] slide, [`Slide::footer`]), so it is left out
    /// here.
    pub footer_apart: bool,
    key: u64,
}

impl SlideTheme {
    /// The `part` of `theme` drawn for `target`.
    #[must_use]
    pub fn new(theme: Arc<ThemeSpec>, target: Arc<ThemeTarget>, part: ThemePart) -> Self {
        let mut hasher = DefaultHasher::new();
        theme.key.hash(&mut hasher);
        part.hash(&mut hasher);
        match part {
            ThemePart::Backdrop => target.backdrop_key().hash(&mut hasher),
            ThemePart::Foreground
            | ThemePart::Overlay
            | ThemePart::OverVideo
            | ThemePart::OverGradient
            | ThemePart::Footer
            | ThemePart::Artwork => {
                target.key().hash(&mut hasher);
            }
        }
        let filters = match part {
            ThemePart::Backdrop => backdrop_filters(&theme, &target),
            ThemePart::Foreground
            | ThemePart::Overlay
            | ThemePart::OverVideo
            | ThemePart::OverGradient
            | ThemePart::Footer
            | ThemePart::Artwork => FilterChain::none(),
        };
        Self {
            theme,
            target,
            part,
            filters,
            footer_apart: false,
            key: hasher.finish(),
        }
    }

    /// The same part with the footer left out (`apart`), for a slide whose
    /// footer is drawn by a slide of its own.
    #[must_use]
    pub fn with_footer_apart(mut self, apart: bool) -> Self {
        if apart != self.footer_apart {
            let mut hasher = DefaultHasher::new();
            self.key.hash(&mut hasher);
            apart.hash(&mut hasher);
            self.key = hasher.finish();
            self.footer_apart = apart;
        }
        self
    }

    /// Lays the theme out at `width` by `height`.
    #[must_use]
    pub fn lay_out(&self, width: u32, height: u32) -> ResolvedTheme {
        let canvas =
            Canvas::new(f64::from(width), f64::from(height)).with_safe_area(self.target.safe);
        lay_out(self.theme.theme(), &self.target.target(), &canvas)
    }

    /// The transition into this slide, as the theme sets it.
    #[must_use]
    pub fn transition(&self) -> crate::Transition {
        transition(&self.lay_out(REFERENCE.0, REFERENCE.1))
    }
}

impl PartialEq for SlideTheme {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Eq for SlideTheme {}

impl Hash for SlideTheme {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key.hash(state);
    }
}

/// The size themes are measured at when a size-independent answer is
/// needed (transitions, backdrop filters, splitting): 1080p.
const REFERENCE: (u32, u32) = (1920, 1080);

/// The backdrop layers' filters, with lengths as fractions of the height.
fn backdrop_filters(theme: &ThemeSpec, target: &ThemeTarget) -> FilterChain {
    let canvas =
        Canvas::new(f64::from(REFERENCE.0), f64::from(REFERENCE.1)).with_safe_area(target.safe);
    let resolved = lay_out(theme.theme(), &target.target(), &canvas);
    let layers: Vec<&ResolvedLayer> = resolved.visible().collect();
    let split = text_split(&layers);
    let height = f64::from(REFERENCE.1);
    FilterChain(
        layers[..split]
            .iter()
            .flat_map(|layer| layer.filters.iter())
            .filter_map(|filter| model_filter(filter, height))
            .collect(),
    )
}

fn model_filter(filter: &ResolvedFilter, height: f64) -> Option<Filter> {
    let amount = filter.amount as f32;
    Some(match &filter.filter_type {
        FilterType::Blur => Filter::Blur {
            radius: (filter.radius / height) as f32,
        },
        FilterType::Brightness => Filter::Brightness(amount),
        FilterType::Contrast => Filter::Contrast(amount),
        FilterType::Saturation => Filter::Saturation(amount),
        FilterType::Tint => Filter::Tint {
            colour: rgba(filter.color?),
            amount,
        },
        FilterType::Greyscale => Filter::Greyscale(amount),
        FilterType::Vignette => Filter::Vignette {
            amount,
            size: filter.size as f32,
        },
        FilterType::Noise => Filter::Noise(amount),
        FilterType::Unknown(_) => return None,
    })
}

/// The index of the first layer that is or holds text: the backdrop is
/// every layer before it.
fn text_split(layers: &[&ResolvedLayer]) -> usize {
    layers
        .iter()
        .position(|layer| holds_text(layer))
        .unwrap_or(layers.len())
}

/// Whether `layer` is the footer: the text of a `copyright` placeholder.
fn is_footer(layer: &ResolvedLayer) -> bool {
    matches!(&layer.content, LayerContent::Text(text) if text.placeholder == Placeholder::Copyright)
}

fn holds_text(layer: &ResolvedLayer) -> bool {
    matches!(layer.content, LayerContent::Text(_))
        || layer
            .children
            .iter()
            .any(|child| !child.hidden && holds_text(child))
}

fn transition(resolved: &ResolvedTheme) -> crate::Transition {
    resolved_transition(&resolved.transition)
}

/// A transition as written in a file (such as a service entry's own),
/// with Opal's defaults for what it leaves out.
#[must_use]
pub fn transition_of(transition: &opal_model::theme::Transition) -> crate::Transition {
    resolved_transition(&opal_model::theme::ResolvedTransition::of(
        Some(transition),
        opal_model::theme::Level::Item,
    ))
}

fn resolved_transition(t: &opal_model::theme::ResolvedTransition) -> crate::Transition {
    use crate::{Direction as D, Transition, TransitionKind as K};
    use opal_model::theme::{Direction, TransitionType};
    let direction = match t.direction {
        Direction::Right => D::Right,
        Direction::Up => D::Up,
        Direction::Down => D::Down,
        _ => D::Left,
    };
    let shape = |shape| K::Shape {
        shape,
        closing: t.direction == Direction::In,
    };
    let axis = if t.direction == Direction::Vertical {
        crate::Axis::Vertical
    } else {
        crate::Axis::Horizontal
    };
    let kind = match t.transition_type {
        TransitionType::Cut => K::Cut,
        TransitionType::BlurIn => K::BlurIn,
        TransitionType::DropIn => K::DropIn,
        TransitionType::Slide => K::Slide(direction),
        TransitionType::FadeAndScale => K::FadeAndScale,
        TransitionType::ThroughBlack => K::ThroughBlack,
        TransitionType::Wipe => K::Wipe(direction),
        TransitionType::Zoom if t.direction == Direction::Out => K::ZoomOut,
        TransitionType::Zoom => K::ZoomIn,
        TransitionType::Rise => K::Rise,
        TransitionType::Reveal => K::Reveal(direction),
        TransitionType::FilmDissolve => K::FilmDissolve,
        TransitionType::Cover => K::Cover(direction),
        TransitionType::Uncover => K::Uncover(direction),
        TransitionType::Split if t.direction == Direction::In => K::SplitIn,
        TransitionType::Split => K::SplitOut,
        TransitionType::Circle => shape(crate::RevealShape::Circle),
        TransitionType::Diamond => shape(crate::RevealShape::Diamond),
        TransitionType::Box => shape(crate::RevealShape::Box),
        TransitionType::Plus => shape(crate::RevealShape::Plus),
        TransitionType::Clock => K::Clock,
        TransitionType::Wedge => K::Wedge,
        TransitionType::Wheel => K::Wheel,
        TransitionType::Blinds => K::Blinds(axis),
        TransitionType::Checkerboard => K::Checkerboard(axis),
        TransitionType::Bars => K::Bars(axis),
        TransitionType::Strips => K::Strips(match t.direction {
            Direction::UpLeft => crate::Corner::UpLeft,
            Direction::UpRight => crate::Corner::UpRight,
            Direction::DownLeft => crate::Corner::DownLeft,
            _ => crate::Corner::DownRight,
        }),
        TransitionType::Comb => K::Comb(axis),
        TransitionType::Newsflash => K::Newsflash,
        TransitionType::Dissolve => K::Dissolve,
        TransitionType::Flash => K::Flash,
        TransitionType::Ripple => K::Ripple,
        TransitionType::Honeycomb => K::Honeycomb,
        TransitionType::Glitter => K::Glitter(direction),
        TransitionType::Shred => K::Shred {
            leaving: t.direction == Direction::Out,
        },
        TransitionType::Window => K::Window(axis),
        TransitionType::Cube => K::Cube(direction),
        TransitionType::Flip => K::Flip(direction),
        TransitionType::Doors => K::Doors(axis),
        TransitionType::Pan => K::Pan(direction),
        TransitionType::FerrisWheel => K::FerrisWheel(direction),
        TransitionType::Conveyor => K::Conveyor(direction),
        TransitionType::Gallery => K::Gallery(direction),
        TransitionType::FlyThrough if t.direction == Direction::Out => K::FlyThroughOut,
        TransitionType::FlyThrough => K::FlyThroughIn,
        _ => K::Fade,
    };
    if kind == K::Cut {
        return Transition::CUT;
    }
    Transition::new(
        kind,
        std::time::Duration::from_secs_f64(t.duration.clamp(0.0, 30.0)),
    )
}

fn rgba(colour: opal_model::theme::Colour) -> Rgba {
    Rgba([colour.r, colour.g, colour.b, colour.a])
}

fn color(colour: opal_model::theme::Colour) -> Color {
    Color::from_rgba8(colour.r, colour.g, colour.b, colour.a)
}

/// Decoded images and embedded fonts, kept between slides.
#[derive(Default)]
pub(crate) struct DrawState {
    images: HashMap<String, Decoded>,
    /// Counts picture lookups, to tell the least recently used.
    clock: u64,
    /// The bytes held by every decoded picture.
    image_bytes: u64,
    embedded: HashSet<u64>,
}

/// A picture as decoded (or `None` if it could not be), and when it was
/// last drawn.
struct Decoded {
    image: Option<ImageData>,
    bytes: u64,
    last_used: u64,
}

/// What decoded pictures may hold between slides. The pictures of the
/// slides just drawn are always kept (see [`MIN_IMAGES`]), so going back
/// and forth between slides doesn't decode them again.
const IMAGE_BUDGET: u64 = 128 << 20;

/// How many decoded pictures are kept however large they are.
const MIN_IMAGES: usize = 4;

/// Pictures are shrunk when decoded to at most this many pixels on their
/// longest side: more than any output shows, and small enough for the
/// renderer's picture texture.
pub const LARGEST_PICTURE: u32 = 4096;

impl fmt::Debug for DrawState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DrawState")
            .field("images", &self.images.len())
            .field("image_bytes", &self.image_bytes)
            .finish_non_exhaustive()
    }
}

impl DrawState {
    fn image(&mut self, assets: &dyn AssetSource, asset: &AssetRef) -> Option<ImageData> {
        let key = asset.hash()?;
        self.clock += 1;
        if let Some(decoded) = self.images.get_mut(key) {
            decoded.last_used = self.clock;
            return decoded.image.clone();
        }
        let image = assets.read(asset).and_then(|bytes| decode_image(&bytes));
        let bytes = image.as_ref().map_or(0, |image| image.data.len() as u64);
        self.forget_images_for(bytes);
        self.image_bytes += bytes;
        self.images.insert(
            key.to_owned(),
            Decoded {
                image: image.clone(),
                bytes,
                last_used: self.clock,
            },
        );
        image
    }

    /// Forgets the least recently drawn pictures until `bytes` more fit in
    /// [`IMAGE_BUDGET`], keeping at least [`MIN_IMAGES`].
    fn forget_images_for(&mut self, bytes: u64) {
        while self.images.len() >= MIN_IMAGES && self.image_bytes + bytes > IMAGE_BUDGET {
            let Some(oldest) = self
                .images
                .iter()
                .min_by_key(|(_, decoded)| decoded.last_used)
                .map(|(key, _)| key.clone())
            else {
                return;
            };
            if let Some(gone) = self.images.remove(&oldest) {
                self.image_bytes -= gone.bytes;
            }
        }
    }

    /// The bytes the decoded pictures take, and how many there are.
    #[cfg(test)]
    fn image_use(&self) -> (u64, usize) {
        (self.image_bytes, self.images.len())
    }
}

/// Decodes a PNG or JPEG file to straight-alpha RGBA, shrunk to at most
/// [`LARGEST_PICTURE`] pixels on its longest side.
#[must_use]
pub fn decode_image(bytes: &[u8]) -> Option<ImageData> {
    let image = decode_rgba(bytes)?;
    Some(ImageData {
        data: Blob::new(Arc::new(image.pixels)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: image.width,
        height: image.height,
    })
}

/// Decodes a PNG or JPEG file to straight-alpha RGBA pixels, shrunk to at
/// most [`LARGEST_PICTURE`] pixels on its longest side.
pub(crate) fn decode_rgba(bytes: &[u8]) -> Option<crate::RgbaImage> {
    let (width, height, rgba) = if bytes.starts_with(b"\x89PNG") {
        decode_png(bytes)?
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        decode_jpeg(bytes)?
    } else {
        return None;
    };
    let image = crate::thumbnail::shrink(
        crate::RgbaImage {
            width,
            height,
            pixels: rgba,
        },
        LARGEST_PICTURE,
    );
    (image.width > 0).then_some(image)
}

fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    buffer.truncate(info.buffer_size());
    let pixels = (info.width as usize) * (info.height as usize);
    let rgba = match info.color_type {
        png::ColorType::Rgba => buffer,
        png::ColorType::Rgb => buffer
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buffer
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => buffer.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    (rgba.len() == pixels * 4).then_some((info.width, info.height, rgba))
}

fn decode_jpeg(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    (pixels.len() == (width as usize) * (height as usize) * 4).then_some((width, height, pixels))
}

/// Draws `slide`'s theme part at `width` by `height`.
pub(crate) fn scene(
    text: &mut TextLayout,
    state: &mut DrawState,
    slide: &Slide,
    theme: &SlideTheme,
    width: u32,
    height: u32,
) -> Scene {
    let resolved = theme.lay_out(width, height);
    let spec = &theme.theme;
    embed_fonts(text, state, spec);
    let mut scene = Scene::new();
    let layers: Vec<&ResolvedLayer> = resolved.visible().collect();
    let split = text_split(&layers);
    let mut painter = Painter {
        text,
        state,
        slide,
        theme,
        resolved: &resolved,
        size: (width, height),
    };
    match theme.part {
        ThemePart::Backdrop => {
            let canvas = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                color(resolved.background),
                None,
                &canvas,
            );
            for layer in &layers[..split] {
                painter.layer(&mut scene, layer);
            }
        }
        ThemePart::Foreground => {
            for layer in &layers[split..] {
                if !(theme.footer_apart && is_footer(layer)) {
                    painter.layer(&mut scene, layer);
                }
            }
        }
        ThemePart::Footer => {
            for layer in &layers[split..] {
                if is_footer(layer) {
                    painter.layer(&mut scene, layer);
                }
            }
        }
        ThemePart::Overlay => {
            for layer in &layers {
                painter.layer(&mut scene, layer);
            }
        }
        ThemePart::Artwork => {
            let canvas = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                color(resolved.background),
                None,
                &canvas,
            );
            for layer in &layers {
                if !holds_text(layer) {
                    painter.layer(&mut scene, layer);
                }
            }
        }
        ThemePart::OverVideo => {
            let above = layers
                .iter()
                .rposition(|layer| matches!(layer.content, LayerContent::Video(_)))
                .map_or(0, |video| video + 1);
            for layer in &layers[above..] {
                if !(theme.footer_apart && is_footer(layer)) {
                    painter.layer(&mut scene, layer);
                }
            }
        }
        ThemePart::OverGradient => {
            let above = layers[..split]
                .iter()
                .position(|layer| is_animated_gradient_layer(layer))
                .map_or(split, |index| index + 1);
            for layer in &layers[above..] {
                if !(theme.footer_apart && is_footer(layer)) {
                    painter.layer(&mut scene, layer);
                }
            }
        }
    }
    scene
}

/// True when `layer` is a full-canvas visible shape filled with an animated
/// gradient (so the compositor draws it live every frame).
fn is_animated_gradient_layer(layer: &ResolvedLayer) -> bool {
    if layer.hidden || layer.props.frame.is_some() {
        return false;
    }
    let LayerContent::Shape(shape) = &layer.content else {
        return false;
    };
    if shape.shape != ShapeKind::Rectangle {
        return false;
    }
    let Some(opal_model::theme::Paint::Gradient(gradient)) = &layer.props.fill else {
        return false;
    };
    gradient.animation.is_some()
        && gradient.gradient_type.is_known()
        && gradient.colour_stops().len() >= 2
}

/// The slide's animated gradient background, if its lowest visible backdrop
/// layer is a full-canvas animated gradient shape.
#[allow(
    clippy::cast_possible_truncation,
    reason = "gradient geometry and colours fit in f32"
)]
fn animated_gradient_for(
    theme: &ThemeSpec,
    target: &ThemeTarget,
) -> Option<crate::slide::AnimatedGradient> {
    let canvas =
        Canvas::new(f64::from(REFERENCE.0), f64::from(REFERENCE.1)).with_safe_area(target.safe);
    let laid = lay_out(theme.theme(), &target.target(), &canvas);
    let layers: Vec<&ResolvedLayer> = laid.visible().collect();
    let split = text_split(&layers);
    let layer = layers[..split]
        .iter()
        .copied()
        .find(|layer| is_animated_gradient_layer(layer))?;
    let Some(opal_model::theme::Paint::Gradient(gradient)) = &layer.props.fill else {
        return None;
    };
    let animation = gradient.animation.as_ref()?;
    let effect = match animation.effect {
        opal_model::theme::GradientMotion::Flow => crate::slide::GradientEffect::Flow,
        opal_model::theme::GradientMotion::Swirl => crate::slide::GradientEffect::Swirl,
        opal_model::theme::GradientMotion::Pulse => crate::slide::GradientEffect::Pulse,
        opal_model::theme::GradientMotion::Wave | opal_model::theme::GradientMotion::Unknown(_) => {
            crate::slide::GradientEffect::Wave
        }
    };
    let raw_stops = gradient.colour_stops();
    if raw_stops.len() < 2 {
        return None;
    }
    let stops = raw_stops
        .into_iter()
        .take(crate::slide::MAX_GRADIENT_STOPS)
        .map(|(at, c)| {
            (
                at as f32,
                [
                    f32::from(c.r) / 255.0,
                    f32::from(c.g) / 255.0,
                    f32::from(c.b) / 255.0,
                    f32::from(c.a) / 255.0,
                ],
            )
        })
        .collect();
    let (cx, cy) = gradient
        .centre
        .as_ref()
        .map_or((0.5, 0.5), opal_model::theme::Focus::clamped);
    let bg = laid.background;
    Some(crate::slide::AnimatedGradient {
        radial: gradient.gradient_type == opal_model::theme::GradientType::Radial,
        angle_deg: gradient.angle.filter(|a| a.is_finite()).unwrap_or(180.0) as f32,
        centre: [cx as f32, cy as f32],
        radius: gradient
            .radius
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(1.0) as f32,
        effect,
        duration: animation.seconds() as f32,
        opacity: layer.opacity.clamp(0.0, 1.0) as f32,
        backdrop_colour: crate::slide::Rgba([bg.r, bg.g, bg.b, bg.a]),
        stops,
        filters: backdrop_filters(theme, target),
    })
}

/// A theme's background video: what [`background_video`] finds.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundVideo {
    /// The file.
    pub asset: AssetRef,
    /// It starts again at its end (or at `end`).
    pub looped: bool,
    /// It has sound.
    pub sound: bool,
    /// Plays from this many seconds in (`None`: the start of the clip).
    pub start: Option<f64>,
    /// Plays to this many seconds in (`None`: the end of the clip).
    pub end: Option<f64>,
}

/// The theme's background video, if it has one: the lowest visible video
/// layer below its text, with its file, whether it loops and has sound,
/// and the part of it that plays.
#[must_use]
pub fn background_video(content: &ThemeContent) -> Option<BackgroundVideo> {
    content
        .layers
        .iter()
        .take_while(|layer| layer.layer_type != opal_model::theme::LayerType::Text)
        .find(|layer| {
            layer.layer_type == opal_model::theme::LayerType::Video
                && !layer.props.hidden.unwrap_or(false)
        })
        .and_then(|layer| {
            Some(BackgroundVideo {
                asset: layer.props.asset.clone()?,
                looped: layer.props.looped.unwrap_or(true),
                sound: !layer.props.muted.unwrap_or(true),
                start: layer.props.start,
                end: layer.props.end,
            })
        })
}

/// A theme's background live feed: a camera or capture device on this
/// computer, by name, a network stream's address, or an NDI source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackgroundFeed {
    /// A camera or capture device, by name.
    Device(String),
    /// A network stream's address.
    Stream(String),
    /// An NDI source, by name.
    Ndi(String),
}

/// The theme's background live feed, if it has one: the lowest visible
/// video layer below its text, when it shows a feed rather than a file.
#[must_use]
pub fn background_feed(content: &ThemeContent) -> Option<BackgroundFeed> {
    let layer = content
        .layers
        .iter()
        .take_while(|layer| layer.layer_type != opal_model::theme::LayerType::Text)
        .find(|layer| {
            layer.layer_type == opal_model::theme::LayerType::Video
                && !layer.props.hidden.unwrap_or(false)
        })?;
    let clean = |text: &Option<String>| text.clone().filter(|t| !t.trim().is_empty());
    match (
        clean(&layer.props.device),
        clean(&layer.props.url),
        clean(&layer.props.ndi),
    ) {
        (Some(device), _, _) => Some(BackgroundFeed::Device(device)),
        (None, Some(url), _) => Some(BackgroundFeed::Stream(url)),
        (None, None, Some(ndi)) => Some(BackgroundFeed::Ndi(ndi)),
        (None, None, None) => None,
    }
}

/// How the theme's background video (see [`background_video`]) fills the
/// screen: its `fit` and `focus`, with the theme's background colour
/// around it when it is contained.
#[must_use]
pub fn background_video_placement(content: &ThemeContent) -> opal_model::media::VideoPlacement {
    use opal_model::media::{VideoFit, VideoPlacement};
    let layer = content
        .layers
        .iter()
        .take_while(|layer| layer.layer_type != opal_model::theme::LayerType::Text)
        .find(|layer| {
            layer.layer_type == opal_model::theme::LayerType::Video
                && !layer.props.hidden.unwrap_or(false)
        });
    let Some(layer) = layer else {
        return VideoPlacement::default();
    };
    let fit = match layer.props.fit {
        Some(opal_model::theme::MediaFit::Contain) => VideoFit::Contain,
        Some(opal_model::theme::MediaFit::Stretch) => VideoFit::Stretch,
        _ => VideoFit::Cover,
    };
    let focus = layer
        .props
        .focus
        .as_ref()
        .map_or((0.5, 0.5), opal_model::theme::Focus::clamped);
    let background = content
        .background
        .as_deref()
        .and_then(|c| content.colour(c))
        .map(|c| [c.r, c.g, c.b, c.a]);
    VideoPlacement {
        fit,
        focus,
        background,
        within: None,
    }
}

/// Makes the theme's font files available, once per theme.
fn embed_fonts(text: &mut TextLayout, state: &mut DrawState, spec: &ThemeSpec) {
    if !state.embedded.insert(spec.key) {
        return;
    }
    for family in &spec.content.fonts {
        for face in &family.faces {
            if let Some(bytes) = spec.assets.read(&face.asset) {
                // A file that is not a font is reported by the theme editor's
                // font check; the text falls back meanwhile.
                let _ = text.embed_font(spec.font_scope(), bytes.as_ref().clone());
            }
        }
    }
}

struct Painter<'a> {
    text: &'a mut TextLayout,
    state: &'a mut DrawState,
    slide: &'a Slide,
    theme: &'a SlideTheme,
    resolved: &'a ResolvedTheme,
    size: (u32, u32),
}

impl Painter<'_> {
    fn layer(&mut self, scene: &mut Scene, layer: &ResolvedLayer) {
        if layer.hidden || layer.opacity <= 0.0 {
            return;
        }
        // A turned layer is drawn upright, then turned about the middle of
        // its box.
        if layer.rotation.abs() > 1e-6 {
            let mut upright = Scene::new();
            let mut flat = layer.clone();
            flat.rotation = 0.0;
            self.layer(&mut upright, &flat);
            let centre = (
                layer.rect.x + layer.rect.width / 2.0,
                layer.rect.y + layer.rect.height / 2.0,
            );
            scene.append(
                &upright,
                Some(Affine::rotate_about(
                    layer.rotation.to_radians(),
                    vello::kurbo::Point::new(centre.0, centre.1),
                )),
            );
            return;
        }
        let blend = blend_mode(&layer.blend);
        let alpha = layer.opacity.clamp(0.0, 1.0) as f32;
        let wrapped = alpha < 1.0
            || blend != BlendMode::default()
            || matches!(layer.content, LayerContent::Group);
        if wrapped {
            let (w, h) = self.size;
            let clip = Rect::new(0.0, 0.0, f64::from(w), f64::from(h));
            scene.push_layer(Fill::NonZero, blend, alpha, Affine::IDENTITY, &clip);
        }
        match &layer.content {
            LayerContent::Text(text) => self.text_layer(scene, layer, text),
            LayerContent::Shape(shape) => draw_shape(scene, layer, shape),
            LayerContent::Image(media) => self.image(scene, layer, media),
            LayerContent::Group => {
                let mut children: Vec<&ResolvedLayer> = layer.children.iter().collect();
                children.sort_by(|a, b| a.z.total_cmp(&b.z));
                for child in children {
                    self.layer(scene, child);
                }
            }
            // Video plays with media (M5); unknown types draw nothing.
            LayerContent::Video(_) | LayerContent::Unknown => {}
        }
        if wrapped {
            scene.pop_layer();
        }
    }

    fn image(&mut self, scene: &mut Scene, layer: &ResolvedLayer, media: &ResolvedMedia) {
        let Some(asset) = &media.asset else { return };
        let Some(image) = self.state.image(self.theme.theme.assets.as_ref(), asset) else {
            return;
        };
        let source = Size::new(f64::from(image.width), f64::from(image.height));
        let placement = media.placement(layer.rect, source);
        let (src, dest) = (placement.source, placement.dest);
        if src.width <= 0.0 || src.height <= 0.0 || dest.width <= 0.0 || dest.height <= 0.0 {
            return;
        }
        let clip = Rect::new(dest.x, dest.y, dest.x + dest.width, dest.y + dest.height);
        let transform = Affine::translate((dest.x, dest.y))
            * Affine::scale_non_uniform(dest.width / src.width, dest.height / src.height)
            * Affine::translate((-src.x, -src.y));
        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip);
        scene.draw_image(&ImageBrush::new(image), transform);
        scene.pop_layer();
    }

    fn text_layer(&mut self, scene: &mut Scene, layer: &ResolvedLayer, text: &ResolvedText) {
        let Some(mut sub) = self.content(text) else {
            return;
        };
        let (w, h) = self.size;
        let (wf, hf) = (f64::from(w), f64::from(h));
        sub.style = placeholder_style(text, layer, hf);
        sub.font_scope = Some(self.theme.theme.font_scope());
        apply_placeholder_marks(&mut sub, text);
        if text.placeholder == Placeholder::Lyrics {
            sub.size_group.clone_from(&self.slide.size_group);
        }
        let frame = TextFrame {
            x: (layer.rect.x / wf) as f32,
            y: (layer.rect.y / hf) as f32,
            width: (layer.rect.width / wf) as f32,
            height: (layer.rect.height / hf) as f32,
            vertical: match text.format.vertical_align {
                ModelVertical::Start => VerticalAlign::Top,
                ModelVertical::End => VerticalAlign::Bottom,
                _ => VerticalAlign::Middle,
            },
        };
        let laid_out = self.text.lay_out_in(&sub, &frame, w, h);
        draw_text(scene, &laid_out, &sub.style);
    }

    /// The text a placeholder shows on this slide, or `None` for nothing.
    fn content(&self, text: &ResolvedText) -> Option<Slide> {
        placeholder_content(self.slide, self.theme, self.resolved, text)
    }
}

/// The text a placeholder shows on `slide`, or `None` for nothing.
fn placeholder_content(
    slide: &Slide,
    theme: &SlideTheme,
    resolved: &ResolvedTheme,
    text: &ResolvedText,
) -> Option<Slide> {
    let target = &theme.target;
    let has_secondary = resolved
        .placeholder(&Placeholder::Secondary)
        .is_some_and(|layer| !layer.hidden);
    let block = |block: TextBlock| Slide {
        primary: block,
        chords: slide.chords,
        ..Slide::default()
    };
    let shown = match &text.placeholder {
        Placeholder::Lyrics => Slide {
            primary: slide.primary.clone(),
            secondary: if has_secondary {
                None
            } else {
                slide.secondary.clone()
            },
            chords: slide.chords,
            optional_breaks: slide.optional_breaks.clone(),
            ..Slide::default()
        },
        Placeholder::Secondary => block(slide.secondary.clone()?),
        Placeholder::Title => block(TextBlock::plain(&target.title)),
        Placeholder::Copyright => {
            let mut lines = footer_text(text.footer.as_ref()?);
            // A passage shown with no reference area: the reference first.
            let has_reference = resolved
                .placeholder(&Placeholder::Reference)
                .is_some_and(|layer| !layer.hidden);
            if let Some(reference) = target.footer.as_ref().and_then(|f| f.reference.as_ref())
                && !has_reference
            {
                lines = if lines.trim().is_empty() {
                    reference.clone()
                } else {
                    format!("{reference}\n{lines}")
                };
            }
            block(TextBlock::plain(&lines))
        }
        Placeholder::Reference => block(TextBlock::plain(
            target.footer.as_ref()?.reference.as_deref()?,
        )),
        Placeholder::Footnotes => block(slide.footnotes.clone()?),
        // The layer's own words stand in where the slide brings none.
        Placeholder::Notes => block(
            slide
                .notes
                .clone()
                .or_else(|| text.text.as_deref().map(TextBlock::plain))?,
        ),
        Placeholder::SlideNumber => {
            let (number, count) = target.number?;
            block(TextBlock::plain(&slide_number(number, count)))
        }
        Placeholder::Next => Slide {
            primary: slide.next.clone()?,
            chords: slide.chords,
            ..Slide::default()
        },
        Placeholder::Clock => block(TextBlock::plain(target.clock.as_deref()?)),
        _ => block(TextBlock::plain(text.text.as_deref()?)),
    };
    (!shown.primary.is_empty()).then_some(shown)
}

/// A text box of a slide, for a presentation file that keeps the words as
/// text: where it is, how it looks and what it says.
#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent marks of the text, each as the theme sets it"
)]
pub struct ExportText {
    /// Its box, as fractions of the canvas: left, top, width, height.
    pub frame: [f32; 4],
    /// The words, line by line, with their own formatting.
    pub block: TextBlock,
    /// The font families to try, in order (empty for Opal's own).
    pub families: Vec<String>,
    /// Bold (a weight of 600 or more).
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strikethrough: bool,
    /// All capitals.
    pub capitals: bool,
    /// The colour, `[r, g, b, a]`.
    pub colour: [u8; 4],
    /// The size the words are drawn at, fitted to the box, as a fraction
    /// of the canvas height.
    pub size: f32,
    /// Line height as a multiple of the size.
    pub line_height: f32,
    /// Across: start, centre, end or justified.
    pub align: Align,
    /// Up and down: start, middle or end.
    pub vertical: ModelVertical,
    /// The footer (a `copyright` placeholder), rather than the words.
    pub footer: bool,
    /// A shadow, `[x, y, blur]` as fractions of the size, with its colour.
    pub shadow: Option<([f32; 3], [u8; 4])>,
}

/// The text boxes `slide` shows at `width` × `height`, bottom first, each
/// with its words fitted as they are drawn. Empty for a slide without a
/// theme.
#[must_use]
pub fn export_texts(
    text: &mut TextLayout,
    slide: &Slide,
    width: u32,
    height: u32,
) -> Vec<ExportText> {
    fn texts<'a>(layers: &'a [ResolvedLayer], out: &mut Vec<&'a ResolvedLayer>) {
        for layer in layers
            .iter()
            .filter(|layer| !layer.hidden && layer.opacity > 0.0)
        {
            if matches!(layer.content, LayerContent::Text(_)) {
                out.push(layer);
            }
            texts(&layer.children, out);
        }
    }
    let Some(theme) = &slide.theme else {
        return Vec::new();
    };
    let resolved = theme.lay_out(width, height);
    let (wf, hf) = (f64::from(width), f64::from(height));
    let mut layers = Vec::new();
    texts(&resolved.layers, &mut layers);
    layers
        .into_iter()
        .filter_map(|layer| {
            let LayerContent::Text(resolved_text) = &layer.content else {
                return None;
            };
            let mut shown = placeholder_content(slide, theme, &resolved, resolved_text)?;
            shown.style = placeholder_style(resolved_text, layer, hf);
            shown.font_scope = Some(theme.theme.font_scope());
            apply_placeholder_marks(&mut shown, resolved_text);
            let frame = TextFrame {
                x: (layer.rect.x / wf) as f32,
                y: (layer.rect.y / hf) as f32,
                width: (layer.rect.width / wf) as f32,
                height: (layer.rect.height / hf) as f32,
                vertical: match resolved_text.format.vertical_align {
                    ModelVertical::Start => VerticalAlign::Top,
                    ModelVertical::End => VerticalAlign::Bottom,
                    _ => VerticalAlign::Middle,
                },
            };
            let fitted = text.fit(&shown, &frame, width, height);
            let format = &resolved_text.format;
            let rgba = |c: opal_model::theme::Colour| [c.r, c.g, c.b, c.a];
            Some(ExportText {
                frame: [frame.x, frame.y, frame.width, frame.height],
                block: shown.primary,
                families: format.families.clone(),
                bold: format.weight >= 600.0,
                italic: format.italic,
                underline: format.underline,
                strikethrough: format.strikethrough,
                capitals: format.caps == ModelCaps::All,
                colour: rgba(format.color),
                size: fitted.font_size,
                line_height: format.line_height as f32,
                align: format.align.clone(),
                vertical: format.vertical_align.clone(),
                footer: resolved_text.placeholder == Placeholder::Copyright,
                shadow: format.shadow.map(|shadow| {
                    (
                        [shadow.x as f32, shadow.y as f32, shadow.blur as f32],
                        rgba(shadow.color),
                    )
                }),
            })
        })
        .collect()
}

/// `slide` as its artwork alone: its theme's background and every layer
/// but text, for a presentation file that keeps the words as text.
#[must_use]
pub fn artwork(slide: &Slide) -> Option<Slide> {
    let theme = slide.theme.as_ref()?;
    let mut art = SlideTheme::new(
        theme.theme.clone(),
        theme.target.clone(),
        ThemePart::Artwork,
    );
    art.footer_apart = false;
    Some(Slide {
        theme: Some(art),
        backdrop: None,
        footer: None,
        ..slide.clone()
    })
}

/// The placeholder's formatting as the renderer's [`SlideStyle`], with
/// sizes as fractions of the output height.
fn placeholder_style(text: &ResolvedText, layer: &ResolvedLayer, height: f64) -> SlideStyle {
    let format = &text.format;
    let size = (format.size / height).max(0.0) as f32;
    let fitting = &text.fitting;
    SlideStyle {
        font_family: font_list(&format.families),
        font_weight: format.weight.clamp(1.0, 1000.0) as u16,
        font_size: size,
        line_height: format.line_height.max(0.5) as f32,
        box_width: 1.0,
        box_height: (layer.rect.height / height) as f32,
        align: match format.align {
            Align::Start => TextAlign::Start,
            Align::End => TextAlign::End,
            Align::Justify => TextAlign::Justify,
            _ => TextAlign::Centre,
        },
        colour: rgba(format.color),
        outline_width: format
            .outline
            .as_ref()
            .map_or(0.0, |o| o.width.max(0.0) as f32),
        outline_colour: format
            .outline
            .as_ref()
            .map_or(Rgba::BLACK, |o| rgba(o.color)),
        shadow_offset: format
            .shadow
            .as_ref()
            .map_or(0.0, |s| s.x.hypot(s.y).max(0.0) as f32),
        shadow: format.shadow.as_ref().map(|s| ShadowStyle {
            x: s.x as f32,
            y: s.y as f32,
            blur: s.blur.max(0.0) as f32,
            colour: rgba(s.color),
        }),
        letter_spacing: format.letter_spacing as f32,
        secondary: SecondaryStyle::default(),
        chords: crate::slide::ChordStyle::default(),
        fit: FitSpec {
            mode: match fitting.mode {
                ModelFit::Fixed => FitMode::Fixed,
                ModelFit::Fill => FitMode::Fill,
                _ => FitMode::Shrink,
            },
            min_size: (fitting.min / height).max(0.0) as f32,
            max_size: fitting
                .max
                .map_or(size.max(0.2), |max| (max / height).max(0.0) as f32),
            balance: fitting.balance,
        },
    }
}

/// Quotes each family for a CSS-style list.
fn font_list(families: &[String]) -> String {
    families
        .iter()
        .map(|family| {
            if matches!(
                family.as_str(),
                "serif" | "sans-serif" | "monospace" | "cursive" | "fantasy" | "system-ui"
            ) {
                family.clone()
            } else {
                format!("\"{}\"", family.replace('"', ""))
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The placeholder's italic, underline, strikethrough, highlight, caps and
/// position apply to runs that do not set their own.
fn apply_placeholder_marks(slide: &mut Slide, text: &ResolvedText) {
    let format = &text.format;
    let caps = match format.caps {
        ModelCaps::All => Caps::All,
        ModelCaps::Small => Caps::Small,
        _ => Caps::Normal,
    };
    let script = match format.position {
        TextPosition::Super => Script::Super,
        TextPosition::Sub => Script::Sub,
        _ => Script::Normal,
    };
    let blocks = std::iter::once(&mut slide.primary).chain(slide.secondary.as_mut());
    for block in blocks {
        for line in &mut block.lines {
            for span in &mut line.spans {
                let style = &mut span.style;
                if style.italic.is_none() && format.italic {
                    style.italic = Some(true);
                }
                style.underline |= format.underline;
                style.strikethrough |= format.strikethrough;
                if style.highlight.is_none() {
                    style.highlight = format.highlight.map(rgba);
                }
                if style.caps == Caps::Normal {
                    style.caps = caps;
                }
                if style.script == Script::Normal {
                    style.script = script;
                }
            }
        }
    }
}

fn blend_mode(blend: &Blend) -> BlendMode {
    let mix = match blend {
        Blend::Multiply => Mix::Multiply,
        Blend::Screen => Mix::Screen,
        Blend::Overlay => Mix::Overlay,
        Blend::Darken => Mix::Darken,
        Blend::Lighten => Mix::Lighten,
        _ => return BlendMode::default(),
    };
    BlendMode::new(mix, Compose::SrcOver)
}

fn brush(paint: &ResolvedPaint) -> Brush {
    let stops = |stops: &[(f64, opal_model::theme::Colour)]| {
        stops
            .iter()
            .map(|(at, colour)| (*at as f32, color(*colour)))
            .collect::<Vec<_>>()
    };
    match paint {
        ResolvedPaint::Solid(colour) => Brush::Solid(color(*colour)),
        ResolvedPaint::Linear {
            start,
            end,
            stops: s,
        } => Brush::Gradient(
            Gradient::new_linear((start.x, start.y), (end.x, end.y))
                .with_stops(stops(s).as_slice()),
        ),
        ResolvedPaint::Radial {
            centre,
            radius,
            stops: s,
        } => Brush::Gradient(
            Gradient::new_radial((centre.x, centre.y), *radius as f32)
                .with_stops(stops(s).as_slice()),
        ),
    }
}

fn draw_shape(scene: &mut Scene, layer: &ResolvedLayer, shape: &ResolvedShape) {
    let r = layer.rect;
    let rect = Rect::new(r.x, r.y, r.x + r.width, r.y + r.height);
    let path = match shape.shape {
        ShapeKind::RoundedRectangle => {
            let radius = shape.radius.min(r.width / 2.0).min(r.height / 2.0).max(0.0);
            RoundedRect::from_rect(rect, radius).to_path(0.1)
        }
        ShapeKind::Ellipse => Ellipse::from_rect(rect).to_path(0.1),
        ShapeKind::Line => Line::new((rect.x0, rect.y0), (rect.x1, rect.y1)).to_path(0.1),
        _ => rect.to_path(0.1),
    };
    if shape.shape != ShapeKind::Line
        && let Some(fill) = &shape.fill
    {
        scene.fill(Fill::NonZero, Affine::IDENTITY, &brush(fill), None, &path);
    }
    if let Some(stroke) = &shape.stroke
        && stroke.width > 0.0
    {
        scene.stroke(
            &Stroke::new(stroke.width),
            Affine::IDENTITY,
            &brush(&stroke.paint),
            None,
            &path,
        );
    }
}

/// The footer's lines in the interface language, as the screens show them.
#[must_use]
pub fn footer_text(footer: &FooterText) -> String {
    match footer {
        FooterText::Template(lines) => lines.join("\n"),
        // Opal's default template is filled in as any other.
        FooterText::Default(footer) => footer
            .fill(&words(|l| l.text(Footer::TEMPLATE_FLUENT)))
            .join("\n"),
    }
}

/// The time of day for a `clock` placeholder, such as "10:42 am", from a
/// 24-hour `hour` and `minute`.
#[must_use]
pub fn clock_text(hour: u8, minute: u8) -> String {
    let twelve = match hour % 12 {
        0 => 12,
        h => h,
    };
    let time = format!("{twelve}:{minute:02}");
    let [am, pm] = opal_model::theme::CLOCK_FLUENT;
    let id = if hour < 12 { am.0 } else { pm.0 };
    let text = words(|l| l.text_with(id, &[("time", time.as_str())]));
    text.chars()
        .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}'))
        .collect()
}

fn slide_number(number: usize, count: usize) -> String {
    let (number, count) = (number.to_string(), count.to_string());
    words(|l| {
        l.text_with(
            opal_model::theme::SLIDE_NUMBER_FLUENT.0,
            &[("number", number.as_str()), ("count", count.as_str())],
        )
    })
}

/// Where a loop is, for a stage display: "3 of 8" (the item showing, of
/// the loop's items).
#[must_use]
pub fn loop_place(number: usize, count: usize) -> String {
    let (number, count) = (number.to_string(), count.to_string());
    words(|l| {
        l.text_with(
            opal_model::theme::LOOP_PLACE_FLUENT.0,
            &[("number", number.as_str()), ("count", count.as_str())],
        )
    })
}

thread_local! {
    static WORDS: opal_i18n::Localiser = opal_i18n::Localiser::new(
        "en-AU",
        &[
            include_str!("../../../i18n/en-AU/theme.ftl"),
            // Section type names, for section labels.
            include_str!("../../../i18n/en-AU/editor.ftl"),
        ],
    )
    .expect("the theme text parses");
}

/// A song section's name as its slides show it: its label, or its type's
/// name and number (`Verse 1`, from `v1`).
fn section_label(slide: &ResolvedSlide) -> String {
    if let Some(label) = slide
        .label
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
    {
        return label.to_owned();
    }
    let name = words(|l| l.text(&format!("editor-type-{}", slide.section_type.as_str())));
    let number: String = slide
        .section
        .as_str()
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    if number.is_empty() {
        name
    } else {
        format!("{name} {number}")
    }
}

fn words(f: impl FnOnce(&opal_i18n::Localiser) -> String) -> String {
    WORDS.with(f)
}

/// What [`build_deck`] builds slides from.
#[derive(Clone, Copy)]
pub struct DeckSource<'a> {
    /// The item.
    pub item: &'a Item,
    /// Its slides, resolved for a variation and languages.
    pub slides: &'a [ResolvedSlide],
    /// The library's reusable styles.
    pub library: &'a dyn StyleLookup,
    /// The church's CCLI licence number, for the copyright footer.
    pub licence: Option<&'a str>,
    /// The computer's footer template (Settings › Songs), for `copyright`
    /// placeholders without their own; `None` for Opal's standard footer.
    pub footer: Option<&'a str>,
    /// Chords shown or hidden, and the look of slides without a theme.
    pub look: &'a SlideLook,
    /// The output's safe area.
    pub safe: SafeArea,
    /// What `clock` placeholders show.
    pub clock: Option<&'a str>,
}

/// An item's slides styled by its theme, before splitting and sharing
/// sizes: what [`build_deck`] and [`deck_fits`] start from.
struct Prepared {
    /// What the theme is laid out for.
    base: Arc<ThemeTarget>,
    /// The lyrics placeholder at the first size, and its text: its box and
    /// formatting drive splitting and the shared size.
    lyrics: Option<(ResolvedLayer, ResolvedText)>,
    /// Each resolved slide, in the placeholder's formatting.
    built: Vec<Slide>,
    /// The theme has a footer and its transition leaves it still: each
    /// slide's footer is drawn apart, over the transition.
    footer_apart: bool,
}

/// `source`'s slides styled by `theme` at `rw` × `rh`.
fn prepare(theme: &Arc<ThemeSpec>, source: &DeckSource<'_>, rw: u32, rh: u32) -> Prepared {
    let DeckSource {
        item,
        slides,
        library,
        licence,
        footer,
        look,
        safe,
        clock,
    } = *source;
    let base = Arc::new(ThemeTarget {
        safe,
        clock: clock.map(str::to_owned),
        ..ThemeTarget::item(item, licence).with_footer_template(footer)
    });
    let overrides: BTreeMap<_, _> = theme.content.style_override_marks();
    let sources = StyleSources {
        theme_overrides: &overrides,
        library,
        fallbacks: &item.style_fallbacks,
        palette: theme.content.palette.as_ref(),
    };
    let reference =
        SlideTheme::new(theme.clone(), base.clone(), ThemePart::Foreground).lay_out(rw, rh);
    let footer_apart = !reference.transition.animate_footer && reference.visible().any(is_footer);
    let lyrics = reference
        .placeholder(&Placeholder::Lyrics)
        .and_then(|layer| match &layer.content {
            LayerContent::Text(text) => Some((layer.clone(), (**text).clone())),
            _ => None,
        });
    // A Bible passage's parts, drawn as the theme says.
    let passage = opal_model::theme::Footer::is_passage(item).then(|| {
        let look = theme
            .content
            .with_palette_applied()
            .bible
            .clone()
            .unwrap_or_default();
        let apart = reference
            .placeholder(&Placeholder::Footnotes)
            .is_some_and(|layer| !layer.hidden);
        let body = lyrics.as_ref().map_or((0.0, Rgba::WHITE), |(_, text)| {
            (text.format.size, rgba(text.format.color))
        });
        (look, apart, body)
    });
    let canvas = opal_model::theme::Size::new(f64::from(rw), f64::from(rh));
    // A song's section labels, when the theme shows them.
    let labels = matches!(item.body, opal_model::Body::Song { .. })
        .then(|| theme.content.with_palette_applied().song.clone())
        .flatten()
        .filter(opal_model::theme::SongLook::shows_labels);
    let body_size = lyrics.as_ref().map_or(0.0, |(_, text)| text.format.size);
    let built = slides
        .iter()
        .map(|resolved| {
            let mut slide = Slide::from_resolved(resolved, &sources, look);
            slide.font_scope = Some(theme.font_scope());
            if let Some((layer, text)) = &lyrics {
                slide.style = placeholder_style(text, layer, f64::from(rh));
            }
            if let Some((look, apart, body)) = &passage {
                let (primary, footnotes) =
                    crate::passage::style_passage(&slide.primary, look, *body, canvas, *apart);
                slide.primary = primary;
                slide.footnotes = footnotes;
            }
            if let Some(look) = &labels
                && !opal_model::cover::is_cover(&resolved.section)
            {
                let label = section_label(resolved);
                let line = crate::passage::label_line(
                    &label,
                    resolved.slide_index > 0,
                    look,
                    body_size,
                    canvas,
                );
                slide.primary.lines.insert(0, line);
                for at in &mut slide.optional_breaks {
                    *at += 1;
                }
            }
            slide
        })
        .collect();
    Prepared {
        base,
        lyrics,
        built,
        footer_apart,
    }
}

/// The lyrics placeholder's box, as fractions of the canvas.
fn lyrics_frame(layer: &ResolvedLayer, rw: u32, rh: u32) -> TextFrame {
    let (wf, hf) = (f64::from(rw), f64::from(rh));
    TextFrame {
        x: (layer.rect.x / wf) as f32,
        y: (layer.rect.y / hf) as f32,
        width: (layer.rect.width / wf) as f32,
        height: (layer.rect.height / hf) as f32,
        vertical: VerticalAlign::Middle,
    }
}

/// Whether each of `source`'s slides fits `theme`'s box for words at the
/// theme's size, without shrinking, on every size in `sizes` (the usual
/// 1920 × 1080 when empty). `None` when the theme has no box for words.
/// Bible passages use it to put as many whole verses on a slide as fit.
#[must_use]
pub fn deck_fits(
    text: &mut TextLayout,
    theme: &Arc<ThemeSpec>,
    source: &DeckSource<'_>,
    sizes: &[(u32, u32)],
) -> Option<Vec<bool>> {
    let sizes = if sizes.is_empty() {
        &[REFERENCE][..]
    } else {
        sizes
    };
    let (rw, rh) = sizes[0];
    embed_fonts_now(text, theme);
    let Prepared { lyrics, built, .. } = prepare(theme, source, rw, rh);
    let (layer, _) = lyrics?;
    let frame = lyrics_frame(&layer, rw, rh);
    Some(
        built
            .iter()
            .map(|slide| {
                let full = slide.style.font_size * 0.999;
                sizes.iter().all(|&(width, height)| {
                    let fit = text.fit(slide, &frame, width, height);
                    !fit.overflows && !fit.below_min && fit.fits_at >= full
                })
            })
            .collect(),
    )
}

/// Where each of `source`'s slides is cut so its words flow onto more
/// slides (see [`crate::split`]): for each slide, the line indices to cut
/// at, empty when it fits as it is. The parts fit `theme`'s box for words
/// on every size in `sizes` (the usual 1920 × 1080 when empty) at once. A
/// song's cover slide is never cut. `None` when the theme has no box for
/// words.
#[must_use]
pub fn deck_flow(
    text: &mut TextLayout,
    theme: &Arc<ThemeSpec>,
    source: &DeckSource<'_>,
    sizes: &[(u32, u32)],
) -> Option<Vec<Vec<usize>>> {
    let sizes = if sizes.is_empty() {
        &[REFERENCE][..]
    } else {
        sizes
    };
    let (rw, rh) = sizes[0];
    embed_fonts_now(text, theme);
    let Prepared { lyrics, built, .. } = prepare(theme, source, rw, rh);
    let (layer, _) = lyrics?;
    let frame = lyrics_frame(&layer, rw, rh);
    Some(
        source
            .slides
            .iter()
            .zip(&built)
            .map(|(resolved, slide)| {
                if opal_model::cover::is_cover(&resolved.section) {
                    Vec::new()
                } else {
                    text.flow_cuts(slide, &frame, sizes)
                }
            })
            .collect(),
    )
}

/// Turns an item's resolved slides into theme slides.
///
/// `sizes` are the outputs the item will be shown on (the first is used
/// when one size is needed). With a `text` layout to measure with, words
/// that don't fit flow onto more slides before any shrinking (see
/// [`crate::split`]); without one, each resolved slide is one slide. Slides share one text size when the
/// theme's lyrics placeholder asks for it. Each slide gets a backdrop,
/// shared between slides whose backdrops are the same.
#[must_use]
pub fn build_deck(
    text: Option<&mut TextLayout>,
    theme: &Arc<ThemeSpec>,
    source: &DeckSource<'_>,
    sizes: &[(u32, u32)],
) -> Vec<Slide> {
    let slides = source.slides;
    let sizes = if sizes.is_empty() {
        &[REFERENCE][..]
    } else {
        sizes
    };
    let (rw, rh) = sizes[0];
    let mut text = text;
    if let Some(text) = text.as_deref_mut() {
        embed_fonts_now(text, theme);
    }
    let Prepared {
        base,
        lyrics,
        mut built,
        footer_apart,
    } = prepare(theme, source, rw, rh);

    // A song's cover slide is never split, and keeps its own size.
    let covers = slides
        .iter()
        .take_while(|slide| opal_model::cover::is_cover(&slide.section))
        .count();
    let cover_slides: Vec<Vec<Slide>> = built.drain(..covers).map(|slide| vec![slide]).collect();
    let consistent = lyrics.as_ref().is_some_and(|(_, l)| l.fitting.consistent);
    // A passage's verses are already put on slides as they fit (and a
    // slide's footnotes and headings never leave it), so it shrinks
    // rather than splits.
    let passage = opal_model::theme::Footer::is_passage(source.item);
    let mut parts: Vec<Vec<Slide>> =
        if let (Some((layer, _)), Some(text), false) = (&lyrics, text, passage) {
            text.split_item(&built, &lyrics_frame(layer, rw, rh), sizes, consistent)
        } else {
            if consistent {
                SizeGroup::share(&mut built);
            }
            built.drain(..).map(|slide| vec![slide]).collect()
        };
    // A slide split to fit keeps its section's label on every piece.
    if let Some(look) = theme.content.song.as_ref().filter(|l| l.shows_labels()) {
        for group in &mut parts {
            let Some(first) = group.first().and_then(|s| s.primary.lines.first()).cloned() else {
                continue;
            };
            if let Some(line) = crate::passage::continued_label(&first, look) {
                for piece in group.iter_mut().skip(1) {
                    piece.primary.lines.insert(0, line.clone());
                }
            }
        }
    }
    parts.splice(0..0, cover_slides);

    let count: usize = parts.iter().map(Vec::len).sum();
    let mut backdrops: HashMap<u64, Arc<Slide>> = HashMap::new();
    let mut animated_gradients: HashMap<u64, Option<Arc<crate::slide::AnimatedGradient>>> =
        HashMap::new();
    let mut number = 0;
    let mut deck = Vec::with_capacity(count);
    for (resolved, group) in slides.iter().zip(parts.iter_mut()) {
        for mut slide in group.drain(..) {
            number += 1;
            let target = Arc::new(ThemeTarget {
                number: Some((number, count)),
                ..(*base)
                    .clone()
                    .slide(&resolved.section, resolved.slide_index)
            });
            let backdrop = SlideTheme::new(theme.clone(), target.clone(), ThemePart::Backdrop);
            let animated = animated_gradients
                .entry(backdrop.key)
                .or_insert_with(|| animated_gradient_for(theme, &target).map(Arc::new))
                .clone();
            let part = if let Some(gradient) = animated {
                slide.animated_gradient = Some(gradient);
                ThemePart::OverGradient
            } else {
                let shared = backdrops.entry(backdrop.key).or_insert_with(|| {
                    Arc::new(Slide {
                        theme: Some(backdrop),
                        ..Slide::default()
                    })
                });
                slide.backdrop = Some(shared.clone());
                ThemePart::Foreground
            };
            if footer_apart {
                slide.footer = Some(Arc::new(Slide {
                    theme: Some(SlideTheme::new(
                        theme.clone(),
                        target.clone(),
                        ThemePart::Footer,
                    )),
                    ..Slide::default()
                }));
            }
            slide.theme =
                Some(SlideTheme::new(theme.clone(), target, part).with_footer_apart(footer_apart));
            deck.push(slide);
        }
    }
    // Each slide knows the next one's text, for stage displays.
    for i in 1..deck.len() {
        let next = deck[i].primary.clone();
        deck[i - 1].next = Some(next);
    }
    deck
}

fn embed_fonts_now(text: &mut TextLayout, theme: &ThemeSpec) {
    for family in &theme.content.fonts {
        for face in &family.faces {
            if let Some(bytes) = theme.assets.read(&face.asset) {
                let _ = text.embed_font(theme.font_scope(), bytes.as_ref().clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_themes_background_video_is_its_lowest_video_below_the_text() {
        use opal_model::theme::{Layer, LayerType};
        let asset = |c: char| AssetRef::new(format!("blake3:{}", c.to_string().repeat(64)));
        let mut hidden = Layer::new("hidden", LayerType::Video);
        hidden.props.asset = Some(asset('a'));
        hidden.props.hidden = Some(true);
        let mut video = Layer::new("video", LayerType::Video);
        video.props.asset = Some(asset('b'));
        video.props.muted = Some(false);
        video.props.start = Some(2.0);
        let text = Layer::new("words", LayerType::Text);
        let mut above = Layer::new("above", LayerType::Video);
        above.props.asset = Some(asset('c'));
        let content = ThemeContent {
            layers: vec![hidden, video, text, above],
            ..ThemeContent::default()
        };
        // Loops by default; this one has sound, and plays from 2 seconds
        // in to the end.
        assert_eq!(
            background_video(&content),
            Some(BackgroundVideo {
                asset: asset('b'),
                looped: true,
                sound: true,
                start: Some(2.0),
                end: None,
            })
        );
        let words_only = ThemeContent {
            layers: vec![Layer::new("words", LayerType::Text)],
            ..ThemeContent::default()
        };
        assert_eq!(background_video(&words_only), None);
    }

    use super::*;

    #[test]
    fn the_default_footer_reads_title_authors_copyright_and_licence() {
        // What the default footer shows: the title and the authors on one
        // line (either alone when the other is missing), the copyright, and
        // the church's licence number, each line only when there is
        // something to show. The licence shows on songs only; the CCLI song
        // number isn't in the default.
        fn expected(f: &Footer) -> String {
            let mut lines = Vec::new();
            let authors = f.authors.join(", ");
            match (f.title.is_empty(), authors.is_empty()) {
                (false, false) => lines.push(format!("{} – {authors}", f.title)),
                (false, true) => lines.push(f.title.clone()),
                (true, false) => lines.push(authors),
                (true, true) => {}
            }
            if let Some(copyright) = &f.copyright {
                lines.push(copyright.clone());
            }
            if let Some(licence) = f.licence.as_ref().filter(|_| f.song) {
                lines.push(format!("CCLI Licence # {licence}"));
            }
            lines.join("\n")
        }
        // Every mix of missing title, authors, copyright, CCLI number,
        // licence and songbook, on a song and on anything else.
        for mask in 0..128 {
            let has = |bit: u32| mask & (1 << bit) != 0;
            let footer = Footer {
                title: if has(0) {
                    "Morning Light".into()
                } else {
                    String::new()
                },
                authors: if has(1) {
                    vec!["Ann Example".into(), "Ben Sample".into()]
                } else {
                    Vec::new()
                },
                copyright: has(2).then(|| "© 2019 Example Music".into()),
                ccli: has(3).then(|| "7654321".into()),
                licence: has(4).then(|| "123456".into()),
                songbooks: if has(5) {
                    vec!["Hymns 12".into()]
                } else {
                    Vec::new()
                },
                song: has(6),
                ..Footer::default()
            };
            let text = footer_text(&footer.text(None));
            assert_eq!(text, expected(&footer), "fields {mask:07b}");
        }
        let number: String = slide_number(3, 7)
            .chars()
            .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}'))
            .collect();
        assert_eq!(number, "3 / 7");
    }

    #[test]
    fn the_clock_reads_in_twelve_hours() {
        assert_eq!(clock_text(10, 42), "10:42 am");
        assert_eq!(clock_text(0, 5), "12:05 am");
        assert_eq!(clock_text(12, 0), "12:00 pm");
        assert_eq!(clock_text(19, 30), "7:30 pm");
    }

    #[test]
    fn images_decode() {
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 2, 1);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
        }
        let image = decode_image(&png).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.data.data(), &[255, 0, 0, 255, 0, 0, 255, 255]);
        assert!(decode_image(b"not an image").is_none());
    }

    fn png_of(width: u32, height: u32) -> Vec<u8> {
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&vec![200; (width * height * 4) as usize])
                .unwrap();
        }
        png
    }

    #[test]
    fn huge_pictures_are_shrunk_when_decoded() {
        let image = decode_image(&png_of(LARGEST_PICTURE * 2, 10)).unwrap();
        assert_eq!((image.width, image.height), (LARGEST_PICTURE, 5));
        assert_eq!(image.data.len(), (LARGEST_PICTURE * 5 * 4) as usize);
    }

    /// Pictures by hash, read from memory.
    #[derive(Debug)]
    struct Pictures(HashMap<String, Vec<u8>>);

    impl AssetSource for Pictures {
        fn read(&self, asset: &AssetRef) -> Option<Arc<Vec<u8>>> {
            self.0.get(asset.hash()?).cloned().map(Arc::new)
        }
    }

    #[test]
    fn decoded_pictures_stay_within_their_budget() {
        // Each picture takes a fifth of the budget.
        let side = ((IMAGE_BUDGET / 5 / 4) as f64).sqrt() as u32;
        let png = png_of(side, side);
        let refs: Vec<AssetRef> = (0..30)
            .map(|n| AssetRef::new(format!("blake3:{n:064x}")))
            .collect();
        let assets = Pictures(
            refs.iter()
                .map(|asset| (asset.hash().unwrap().to_owned(), png.clone()))
                .collect(),
        );
        let mut state = DrawState::default();
        for asset in &refs {
            assert!(state.image(&assets, asset).is_some());
            // The first picture is on every slide, so it stays.
            assert!(state.image(&assets, &refs[0]).is_some());
            let (bytes, _) = state.image_use();
            assert!(bytes <= IMAGE_BUDGET, "{bytes} bytes held");
        }
        assert_eq!(state.image_use().1, 5);
        assert!(state.images.contains_key(refs[0].hash().unwrap()));
        assert!(state.images.contains_key(refs[29].hash().unwrap()));
    }
}
