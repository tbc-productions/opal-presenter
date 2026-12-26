//! Layers: text placeholders, shapes, images, video and groups, and the
//! constraint layout that places them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::AssetRef;
use crate::names::named_enum;

use super::format::{Fitting, TextFormat};
use super::geometry::{Colour, Point, Rect, Size};
use super::patch::patchable;

macro_rules! simple_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            /// The id as written.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// Whether the id is letters, digits, `-` and `_`, and not empty.
            #[must_use]
            pub fn is_valid(&self) -> bool {
                !self.0.is_empty()
                    && self
                        .0
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            }
        }

        impl From<&str> for $name {
            fn from(text: &str) -> Self {
                Self(text.to_owned())
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}({:?})", stringify!($name), self.0)
            }
        }

        impl std::borrow::Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }
    };
}

pub(crate) use simple_id;

simple_id! {
    /// A layer's id, unique across the whole theme (its shared layers,
    /// every master's layers and every group's children), so changes can
    /// name it: letters, digits, `-` and `_`.
    LayerId
}

named_enum! {
    /// What a layer draws.
    pub enum LayerType {
        /// Text: a placeholder filled from the item, or fixed text.
        Text = "text",
        /// A rectangle, rounded rectangle, ellipse or line.
        Shape = "shape",
        /// A still image.
        Image = "image",
        /// A video.
        Video = "video",
        /// Other layers, laid out inside this one's box.
        Group = "group",
    }
}

/// One layer of a theme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    /// Unique across the theme.
    pub id: LayerId,
    /// What the layer draws.
    #[serde(rename = "type")]
    pub layer_type: LayerType,
    /// A name for the theme editor; the id is used when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its properties. Masters, aspect layouts and items change these.
    #[serde(flatten)]
    pub props: LayerProps,
    /// A group's layers, bottom first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<Layer>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Layer {
    /// A layer with nothing set.
    #[must_use]
    pub fn new(id: &str, layer_type: LayerType) -> Self {
        Self {
            id: LayerId::from(id),
            layer_type,
            name: None,
            props: LayerProps::default(),
            layers: Vec::new(),
            extra: Extra::new(),
        }
    }

    /// This layer and every layer inside it, depth first.
    pub fn walk(&self) -> Box<dyn Iterator<Item = &Self> + '_> {
        Box::new(std::iter::once(self).chain(self.layers.iter().flat_map(Self::walk)))
    }
}

/// A change to a layer: any of its properties, but not its id, type or
/// children. A layer cannot be added or removed this way; set `hidden`
/// instead.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LayerPatch {
    /// The properties it sets.
    #[serde(flatten)]
    pub props: LayerProps,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Changes to layers, by layer id.
pub type LayerPatches = BTreeMap<LayerId, LayerPatch>;

/// A layer's properties. Every one is optional: a level that leaves one out
/// takes it from the level below (see [`super::patch`]). Properties that do
/// not apply to the layer's type are kept but ignored.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerProps {
    /// Where the layer goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    /// Stacking order: higher is drawn later (on top). Layers with the same
    /// `z` keep their order in the file, the theme's shared layers before
    /// the master's. Default 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f64>,
    /// Not drawn. Default `false`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// 0 (invisible) to 1 (opaque). Default 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    /// Turned about the middle of its box, in degrees clockwise. Default 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f64>,
    /// How the layer combines with what is under it. Default `normal`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<Blend>,
    /// Effects applied to the layer, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Vec<Filter>>,
    /// Text: what fills it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<Placeholder>,
    /// Text: the words of a `custom` placeholder, or a `copyright`
    /// placeholder's template (see [`super::footer`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Text: how it looks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<TextFormat>,
    /// Text: how it fits its box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fitting: Option<Fitting>,
    /// Shape: which one. Default `rectangle`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<ShapeKind>,
    /// Shape: corner radius of a `rounded-rectangle` (a bare number is a
    /// fraction of the canvas's shorter side).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<Length>,
    /// Shape: what fills it. None by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Paint>,
    /// Shape: its outline. None by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<Stroke>,
    /// Image or video: the file, from the library's assets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<AssetRef>,
    /// Image or video: what the file is called, as it was chosen (the
    /// library's title for it), for showing in the editors. Optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_name: Option<String>,
    /// Image or video: how it fills the box. Default `cover`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<MediaFit>,
    /// Image or video: the point to keep in view when cropping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<Focus>,
    /// Video: start again at the end. Default `true`.
    #[serde(rename = "loop", default, skip_serializing_if = "Option::is_none")]
    pub looped: Option<bool>,
    /// Video: no sound. Default `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    /// Video: play from this many seconds in. Default the start of the
    /// clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    /// Video: play to this many seconds in (going round to `start` when it
    /// loops). Default the end of the clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    /// Video: a live feed instead of a file: the camera or capture
    /// device's name, as the computer lists it. Each computer finds its
    /// own device by this name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Video: a live feed instead of a file: a network stream's address
    /// (as for a live feed item's `url`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Video: a live feed instead of a file: an NDI source's name, as NDI
    /// lists it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ndi: Option<String>,
}

patchable!(LayerProps {
    nested frame = "frame",
    leaf z = "z",
    leaf hidden = "hidden",
    leaf opacity = "opacity",
    leaf rotation = "rotation",
    leaf blend = "blend",
    leaf filters = "filters",
    leaf placeholder = "placeholder",
    leaf text = "text",
    nested format = "format",
    nested fitting = "fitting",
    leaf shape = "shape",
    leaf radius = "radius",
    leaf fill = "fill",
    nested stroke = "stroke",
    leaf asset = "asset",
    leaf asset_name = "assetName",
    leaf fit = "fit",
    leaf focus = "focus",
    leaf looped = "loop",
    leaf muted = "muted",
    leaf start = "start",
    leaf end = "end",
    leaf device = "device",
    leaf url = "url",
});

named_enum! {
    /// What fills a text layer.
    pub enum Placeholder {
        /// The slide's lyrics or text, in the main language.
        Lyrics = "lyrics",
        /// The slide's text in the second language, when two are shown.
        Secondary = "secondary",
        /// The item's title.
        Title = "title",
        /// The song's copyright, authors and CCLI number.
        Copyright = "copyright",
        /// The slide's number, such as "3 / 7".
        SlideNumber = "slide-number",
        /// Fixed words, from the layer's `text`.
        Custom = "custom",
        /// The next slide's text (stage displays).
        Next = "next",
        /// The time of day (stage displays).
        Clock = "clock",
        /// A Bible passage's reference line (Settings › Bibles ›
        /// Reference); empty for anything else.
        Reference = "reference",
        /// A Bible passage slide's footnotes, one a line, each after its
        /// raised letter; empty for anything else.
        Footnotes = "footnotes",
        /// A presentation slide's speaker notes, with their formatting
        /// (stage displays); empty for anything else.
        Notes = "notes",
    }
}

/// Where a layer goes: per-axis constraints inside an area.
///
/// Each axis is placed on its own. The area (the canvas, its safe area, or
/// inside a group the group's box) is inset by the `start` and `end`
/// margins; `stretch` fills what is left, and `start`, `centre` and `end`
/// put a box of `size` at the start, centre or end of it. Without a size
/// the box fills what is left, so a frame with nothing set covers its area.
/// `min` and `max` clamp the size, then `aspect` fits a box of that shape
/// inside the result.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// What the layer is placed in. Default `canvas`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<Area>,
    /// Across.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<Axis>,
    /// Down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<Axis>,
    /// A fixed shape (width / height) for images and logos: the largest box
    /// of this shape that fits the one the axes give, placed by their
    /// anchors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect: Option<f64>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

patchable!(Frame {
    leaf area = "area",
    nested x = "x",
    nested y = "y",
    leaf aspect = "aspect",
} extra extra);

/// The constraints on one axis. Bare numbers are fractions of the area
/// along this axis (its width for `x`, its height for `y`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Axis {
    /// Which edge the box keeps to. Default `centre`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Anchor>,
    /// Margin at the start (left or top). Default 0. May be negative to
    /// bleed past the area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Length>,
    /// Margin at the end (right or bottom). Default 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Length>,
    /// The box's size. Default: everything between the margins. Ignored
    /// by `stretch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Length>,
    /// The smallest the box may be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<Length>,
    /// The largest the box may be (keeps lyrics readable on very wide
    /// screens).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<Length>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

patchable!(Axis {
    leaf anchor = "anchor",
    leaf start = "start",
    leaf end = "end",
    leaf size = "size",
    leaf min = "min",
    leaf max = "max",
} extra extra);

named_enum! {
    /// Which part of the area a box keeps to on one axis.
    pub enum Anchor {
        /// The start: left or top.
        Start = "start",
        /// The middle.
        Centre = "centre",
        /// The end: right or bottom.
        End = "end",
        /// Fill the area between the margins, whatever the size says.
        Stretch = "stretch",
    }
}

named_enum! {
    /// What a frame is placed in.
    pub enum Area {
        /// The whole canvas (inside a group: the group's box).
        Canvas = "canvas",
        /// The output's safe area (inside a group: the part of the group's
        /// box in the safe area).
        Safe = "safe",
    }
}

/// A length relative to the screen, never in pixels.
///
/// A bare number is a fraction of the property's own basis (for a frame,
/// its area along the axis; for a font size, the canvas height; the
/// format specification lists each). An object adds up fractions of
/// several things: `base` (the property's own basis), `w` and `h` (the
/// canvas width and height), `min` and `max` (its shorter and longer
/// side). So `{"min": 0.04}` is the same margin on every screen shape, and
/// `{"base": 1, "min": -0.08}` is the whole area less a margin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Length {
    /// A fraction of the property's basis.
    Fraction(f64),
    /// A sum of fractions.
    Terms(LengthTerms),
}

/// The terms of a [`Length`] written as an object.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LengthTerms {
    /// Fraction of the property's own basis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<f64>,
    /// Fraction of the canvas width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
    /// Fraction of the canvas height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<f64>,
    /// Fraction of the canvas's shorter side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// Fraction of the canvas's longer side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// Units this version does not know. They count as 0.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Length {
    /// A fraction of the canvas height.
    #[must_use]
    pub fn h(value: f64) -> Self {
        Self::Terms(LengthTerms {
            h: Some(value),
            ..LengthTerms::default()
        })
    }

    /// A fraction of the canvas's shorter side.
    #[must_use]
    pub fn min(value: f64) -> Self {
        Self::Terms(LengthTerms {
            min: Some(value),
            ..LengthTerms::default()
        })
    }

    /// The length in pixels, where `basis` is the property's own basis in
    /// pixels and `canvas` the canvas size. Values that are not finite
    /// count as 0.
    #[must_use]
    pub fn resolve(&self, basis: f64, canvas: Size) -> f64 {
        let finite = |v: Option<f64>| v.filter(|v| v.is_finite()).unwrap_or(0.0);
        match self {
            Self::Fraction(v) => finite(Some(*v)) * basis,
            Self::Terms(t) => {
                finite(t.base) * basis
                    + finite(t.w) * canvas.width
                    + finite(t.h) * canvas.height
                    + finite(t.min) * canvas.shorter()
                    + finite(t.max) * canvas.longer()
            }
        }
    }

    /// Every number in the length.
    pub(crate) fn numbers(&self) -> Vec<f64> {
        match self {
            Self::Fraction(v) => vec![*v],
            Self::Terms(t) => [t.base, t.w, t.h, t.min, t.max]
                .into_iter()
                .flatten()
                .collect(),
        }
    }
}

named_enum! {
    /// How a layer combines with the layers under it.
    pub enum Blend {
        /// Drawn over them.
        Normal = "normal",
        /// Darkens: multiplies the colours.
        Multiply = "multiply",
        /// Lightens: the inverse of multiply.
        Screen = "screen",
        /// Multiply in the darks, screen in the lights.
        Overlay = "overlay",
        /// The darker of the two.
        Darken = "darken",
        /// The lighter of the two.
        Lighten = "lighten",
    }
}

/// An effect on a layer. The renderer implements them; unknown types are
/// kept and skipped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    /// Which effect.
    #[serde(rename = "type")]
    pub filter_type: FilterType,
    /// How strong it is. For `brightness`, `contrast` and `saturation`, 1
    /// leaves the layer unchanged (0 is black, flat grey, or no colour);
    /// for `tint`, `greyscale` and `vignette`, 0 is none and 1 is full.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<f64>,
    /// `blur`: the radius (a bare number is a fraction of the canvas's
    /// shorter side). Default 0.01.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<Length>,
    /// `tint`: the colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// `vignette`: how much of the layer, from the centre towards the
    /// corners, is left clear (0 to 1). Default 0.5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

named_enum! {
    /// Which effect a [`Filter`] is.
    pub enum FilterType {
        /// Gaussian blur.
        Blur = "blur",
        /// Brighter or darker.
        Brightness = "brightness",
        /// More or less contrast.
        Contrast = "contrast",
        /// More or less colour.
        Saturation = "saturation",
        /// Washes the layer with a colour.
        Tint = "tint",
        /// Takes the colour out.
        Greyscale = "greyscale",
        /// Darkens towards the edges.
        Vignette = "vignette",
        /// Adds subtle film grain.
        Noise = "noise",
    }
}

impl FilterType {
    /// The `amount` used when a filter does not give one.
    #[must_use]
    pub const fn default_amount(&self) -> f64 {
        match self {
            Self::Tint | Self::Vignette => 0.5,
            Self::Noise => 0.25,
            _ => 1.0,
        }
    }
}

named_enum! {
    /// A shape layer's shape. It fills the layer's box.
    pub enum ShapeKind {
        /// A rectangle.
        Rectangle = "rectangle",
        /// A rectangle with rounded corners (`radius`).
        RoundedRectangle = "rounded-rectangle",
        /// An ellipse touching the box's edges.
        Ellipse = "ellipse",
        /// A line from the box's top-left corner to its bottom-right one:
        /// give the box no height for a horizontal line, no width for a
        /// vertical one.
        Line = "line",
    }
}

/// What fills a shape: a colour (`"#RRGGBB"` or `"#RRGGBBAA"`) or a
/// gradient.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Paint {
    /// A solid colour.
    Colour(String),
    /// A gradient.
    Gradient(Gradient),
}

/// A gradient between colour stops.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    /// `linear` or `radial`.
    #[serde(rename = "type")]
    pub gradient_type: GradientType,
    /// `linear`: the direction in degrees, clockwise from pointing up, so
    /// 90 runs left to right and 180 (the default) top to bottom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    /// `radial`: the centre, as fractions of the box. Default the middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centre: Option<Focus>,
    /// `radial`: the radius, as a fraction of the distance from the centre
    /// to the box's farthest corner. Default 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// The colours along the gradient, in order.
    #[serde(default)]
    pub stops: Vec<GradientStop>,
    /// Optional motion applied to the gradient.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<GradientAnimation>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Default cycle duration for an animated gradient, in seconds.
pub const DEFAULT_GRADIENT_DURATION: f64 = 12.0;

/// Motion applied to a [`Gradient`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientAnimation {
    /// How the gradient moves: `wave`, `flow`, `swirl` or `pulse`.
    pub effect: GradientMotion,
    /// Seconds for one full cycle (greater than 0; default 12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl GradientAnimation {
    /// The cycle duration in seconds, falling back to [`DEFAULT_GRADIENT_DURATION`]
    /// when unset or invalid.
    #[must_use]
    pub fn seconds(&self) -> f64 {
        self.duration
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(DEFAULT_GRADIENT_DURATION)
    }
}

named_enum! {
    /// How an animated [`Gradient`] moves.
    pub enum GradientMotion {
        /// Silky undulating waves with subtle depth, like flowing fabric.
        Wave = "wave",
        /// Fluid domain-warped currents drifting along the gradient.
        Flow = "flow",
        /// Slow organic swirls gently folding the colours together.
        Swirl = "swirl",
        /// Soft luminous clouds breathing in and out.
        Pulse = "pulse",
    }
}

named_enum! {
    /// A [`Gradient`]'s type.
    pub enum GradientType {
        /// Along a line.
        Linear = "linear",
        /// Out from a centre.
        Radial = "radial",
    }
}

/// A colour at a point along a gradient.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    /// Where, from 0 (the start) to 1 (the end).
    pub at: f64,
    /// The colour.
    pub color: String,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Gradient {
    /// A linear gradient's start and end points in `rect`, chosen (as CSS
    /// does) so the first and last stops land exactly on opposite corners.
    #[must_use]
    pub fn line(&self, rect: Rect) -> (Point, Point) {
        let angle = self
            .angle
            .filter(|a| a.is_finite())
            .unwrap_or(180.0)
            .to_radians();
        let (dx, dy) = (angle.sin(), -angle.cos());
        let half = f64::midpoint(rect.width * dx.abs(), rect.height * dy.abs());
        let c = rect.centre();
        (
            Point {
                x: c.x - dx * half,
                y: c.y - dy * half,
            },
            Point {
                x: c.x + dx * half,
                y: c.y + dy * half,
            },
        )
    }

    /// A radial gradient's centre and radius in `rect`.
    #[must_use]
    pub fn circle(&self, rect: Rect) -> (Point, f64) {
        let (fx, fy) = self.centre.as_ref().map_or((0.5, 0.5), Focus::clamped);
        let centre = Point {
            x: rect.x + fx * rect.width,
            y: rect.y + fy * rect.height,
        };
        let far_x = fx.max(1.0 - fx) * rect.width;
        let far_y = fy.max(1.0 - fy) * rect.height;
        let radius = self
            .radius
            .filter(|r| r.is_finite() && *r >= 0.0)
            .unwrap_or(1.0);
        (centre, far_x.hypot(far_y) * radius)
    }

    /// The stops with their colours read, in order of position. Stops whose
    /// colour does not parse are skipped; positions are clamped to 0..=1.
    #[must_use]
    pub fn colour_stops(&self) -> Vec<(f64, Colour)> {
        let mut stops: Vec<_> = self
            .stops
            .iter()
            .filter_map(|s| {
                let at = if s.at.is_finite() {
                    s.at.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                Colour::parse(&s.color).map(|c| (at, c))
            })
            .collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        stops
    }
}

/// A shape's outline.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    /// Its width (a bare number is a fraction of the canvas's shorter
    /// side). Default 0.005.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Length>,
    /// Its colour or gradient. Default white.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paint: Option<Paint>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

patchable!(Stroke {
    leaf width = "width",
    leaf paint = "paint",
} extra extra);

named_enum! {
    /// How an image or video fills its box.
    pub enum MediaFit {
        /// Fill the box, cropping what does not fit (around the focal
        /// point).
        Cover = "cover",
        /// Show all of it, leaving bars where the shapes differ.
        Contain = "contain",
        /// Fill the box exactly, changing its shape.
        Stretch = "stretch",
    }
}

/// A point in a picture or box, as fractions of its width and height from
/// the top left. Unset coordinates are the middle (0.5).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Focus {
    /// Across, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    /// Down, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Focus {
    /// The point, with unset or out-of-range coordinates made usable.
    #[must_use]
    pub fn clamped(&self) -> (f64, f64) {
        let clamp = |v: Option<f64>| {
            v.filter(|v| v.is_finite())
                .map_or(0.5, |v| v.clamp(0.0, 1.0))
        };
        (clamp(self.x), clamp(self.y))
    }
}

impl LayerProps {
    /// Whether a video layer shows a live feed (a device, a stream or an
    /// NDI source) rather than a file.
    #[must_use]
    pub fn is_feed(&self) -> bool {
        self.device.as_deref().is_some_and(|d| !d.trim().is_empty())
            || self.url.as_deref().is_some_and(|u| !u.trim().is_empty())
            || self.ndi.as_deref().is_some_and(|n| !n.trim().is_empty())
    }
}
