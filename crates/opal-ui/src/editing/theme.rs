//! The theme editor's view of a theme: which layers it edits, their values as
//! the inspector shows them, and the changes the inspector's controls make,
//! written as `theme.*` command changes.
//!
//! Everything stays relative, as in the file. Font sizes are shown in
//! points, as on a screen 1080 pixels high (a point is 1/72 inch, drawn at
//! 96 pixels to the inch), and scale with the screen; the file keeps them
//! as fractions of the screen's height. Positions are percentages of the
//! layer's area, outlines and shadows percentages of the font size.

use opal_model::text::{Caps, TextPosition};
use opal_model::theme::{
    Align, Anchor, Axis, FitMode, Layer, LayerId, LayerType, Length, Placeholder, Rect,
    ResolvedLayer, Size, ThemeContent, TransitionType, VerticalAlign,
};
use opal_model::{Body, Item};
use serde_json::{Value, json};

/// The screen shape the theme editor always shows first.
pub const MAIN_SHAPE: (u32, u32) = (16, 9);

/// The common screen shapes offered for adding beside 16:9 in the theme
/// editor (any other can be typed).
pub const COMMON_SHAPES: [(u32, u32); 6] = [(16, 10), (4, 3), (21, 9), (32, 9), (9, 16), (1, 1)];

/// A screen shape as it is written, such as "4:3".
#[must_use]
pub fn shape_label((w, h): (u32, u32)) -> String {
    format!("{w}:{h}")
}

/// The nine anchor positions' Fluent names, top left first.
pub const ANCHORS: [&str; 9] = [
    "anchor-top-left",
    "anchor-top",
    "anchor-top-right",
    "anchor-left",
    "anchor-centre",
    "anchor-right",
    "anchor-bottom-left",
    "anchor-bottom",
    "anchor-bottom-right",
];

/// The smallest font size the inspector takes, in points.
pub const MIN_POINTS: f64 = 4.0;
/// The largest font size the inspector takes, in points (half the screen's
/// height).
pub const MAX_POINTS: f64 = 405.0;

/// The headings the transitions are offered under, in order: the ends
/// of their Fluent ids (`ribbon-transitions-…`).
pub const TRANSITION_GROUPS: [&str; 5] = ["subtle", "movement", "shapes", "patterns", "exciting"];

/// Where each group after the first starts in [`TRANSITIONS`].
const GROUP_STARTS: [usize; 4] = [9, 16, 23, 30];

/// Which of [`TRANSITION_GROUPS`] `kind` is offered under.
#[must_use]
pub fn transition_group(kind: &TransitionType) -> usize {
    let place = TRANSITIONS.iter().position(|k| k == kind).unwrap_or(0);
    GROUP_STARTS.iter().filter(|start| place >= **start).count()
}

/// The transitions offered, in order.
pub const TRANSITIONS: [TransitionType; 43] = [
    TransitionType::Cut,
    TransitionType::Fade,
    TransitionType::ThroughBlack,
    TransitionType::BlurIn,
    TransitionType::DropIn,
    TransitionType::FadeAndScale,
    TransitionType::Rise,
    TransitionType::Reveal,
    TransitionType::FilmDissolve,
    TransitionType::Slide,
    TransitionType::Wipe,
    TransitionType::Cover,
    TransitionType::Uncover,
    TransitionType::Split,
    TransitionType::Zoom,
    TransitionType::Pan,
    TransitionType::Circle,
    TransitionType::Diamond,
    TransitionType::Box,
    TransitionType::Plus,
    TransitionType::Clock,
    TransitionType::Wedge,
    TransitionType::Wheel,
    TransitionType::Blinds,
    TransitionType::Checkerboard,
    TransitionType::Bars,
    TransitionType::Strips,
    TransitionType::Comb,
    TransitionType::Newsflash,
    TransitionType::Dissolve,
    TransitionType::Flash,
    TransitionType::Ripple,
    TransitionType::Honeycomb,
    TransitionType::Glitter,
    TransitionType::Shred,
    TransitionType::Window,
    TransitionType::Cube,
    TransitionType::Flip,
    TransitionType::Doors,
    TransitionType::FerrisWheel,
    TransitionType::Conveyor,
    TransitionType::Gallery,
    TransitionType::FlyThrough,
];

/// The directions a slide or wipe can take, as they are written; the theme
/// editor shows them for every transition, enabled for those with one.
pub const DIRECTIONS: [&str; 4] = ["left", "right", "up", "down"];

/// The ways a zoom can go.
pub const ZOOMS: [&str; 2] = ["in", "out"];
/// The ways a split goes, as they are written: the default first.
pub const SPLITS: [&str; 2] = ["out", "in"];
/// Whether slats, squares, bars and strips lie or move across or up and
/// down.
pub const LYING: [&str; 2] = ["horizontal", "vertical"];
/// Whether doors meet along an upright line or one lying flat: the
/// default first.
pub const STANDING: [&str; 2] = ["vertical", "horizontal"];
/// The corners a stepped edge can cross to.
pub const CORNERS: [&str; 4] = ["down-right", "down-left", "up-right", "up-left"];

/// Each weight's name in Fluent (`theme-editor-weight-…`), from 100 to
/// 900.
pub const WEIGHT_NAMES: [&str; 9] = [
    "thin",
    "extra-light",
    "light",
    "regular",
    "medium",
    "semibold",
    "bold",
    "extra-bold",
    "black",
];

/// The name (in [`WEIGHT_NAMES`]) of `weight`, to the nearest hundred.
#[must_use]
pub fn weight_name(weight: f64) -> &'static str {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 1 to 9"
    )]
    let at = (weight / 100.0).round().clamp(1.0, 9.0) as usize;
    WEIGHT_NAMES[at - 1]
}

/// The theme's content, if `item` is a theme.
#[must_use]
pub fn content(item: &Item) -> Option<&ThemeContent> {
    item.body.theme()
}

/// Changes the theme's content, if `item` is a theme.
pub fn change(item: &mut Item, f: impl FnOnce(&mut ThemeContent)) {
    if let Body::Theme { content, .. } = &mut item.body {
        f(content);
    }
}

/// A text layer the theme editor can choose.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayer {
    /// Its id.
    pub id: LayerId,
    /// Its name, or its id.
    pub name: String,
    /// What fills it.
    pub placeholder: Option<Placeholder>,
}

/// Every text layer in the theme, shared layers first, then each
/// master's (each once).
#[must_use]
pub fn text_layers(content: &ThemeContent) -> Vec<TextLayer> {
    content
        .all_layers()
        .filter(|layer| layer.layer_type == LayerType::Text)
        .map(|layer| TextLayer {
            id: layer.id.clone(),
            name: layer
                .name
                .clone()
                .unwrap_or_else(|| layer.id.as_str().to_owned()),
            placeholder: layer.props.placeholder.clone(),
        })
        .collect()
}

/// The text layers the Text page offers: all but the copyright footer.
#[must_use]
pub fn words_layers(content: &ThemeContent) -> Vec<TextLayer> {
    text_layers(content)
        .into_iter()
        .filter(|layer| layer.placeholder != Some(Placeholder::Copyright))
        .collect()
}

/// The copyright footer's layer, if the theme has one.
#[must_use]
pub fn footer_layer(content: &ThemeContent) -> Option<LayerId> {
    text_layers(content)
        .into_iter()
        .find(|layer| layer.placeholder == Some(Placeholder::Copyright))
        .map(|layer| layer.id)
}

/// A copyright footer, `id`, named `name`, in the footer's usual place
/// along the bottom: for a theme that has none.
///
/// # Panics
///
/// Never: the layer is built from known parts.
#[must_use]
pub fn new_footer(id: &LayerId, name: &str) -> Layer {
    let json = json!({
        "id": id.as_str(),
        "name": name,
        "type": "text",
        "placeholder": Placeholder::Copyright.as_str(),
        "frame": strip_nulls(standard_frame(Some(&Placeholder::Copyright))["frame"].clone()),
        "format": {"size": 0.022},
        "fitting": {"mode": "shrink"},
    });
    serde_json::from_value(json).expect("a footer the editor builds is well formed")
}

/// The layer the Text page starts on: the main words.
#[must_use]
pub fn main_layer(content: &ThemeContent) -> Option<LayerId> {
    let layers = words_layers(content);
    layers
        .iter()
        .find(|layer| layer.placeholder == Some(Placeholder::Lyrics))
        .or_else(|| layers.first())
        .map(|layer| layer.id.clone())
}

/// A part of the slide the theme editor can choose and change: a text
/// layer, or a picture placed over the background.
#[derive(Debug, Clone, PartialEq)]
pub struct SlideArea {
    /// Its layer.
    pub id: LayerId,
    /// Its name, or its id.
    pub name: String,
    /// What fills it, for a text layer.
    pub placeholder: Option<Placeholder>,
    /// It is a picture, not text.
    pub picture: bool,
}

impl SlideArea {
    /// Whether the editor can take it away: anything but the words and
    /// the footer, sitting directly in the shared layers or a layout.
    #[must_use]
    pub fn removable(&self, content: &ThemeContent) -> bool {
        !matches!(
            self.placeholder,
            Some(Placeholder::Lyrics | Placeholder::Copyright)
        ) && is_top_level(content, &self.id)
    }
}

/// The areas the theme editor offers: the words and the other text
/// layers, the footer, then the pictures placed over the background.
#[must_use]
pub fn areas(content: &ThemeContent) -> Vec<SlideArea> {
    let text = |layer: TextLayer| SlideArea {
        id: layer.id,
        name: layer.name,
        placeholder: layer.placeholder,
        picture: false,
    };
    let background = opal_model::theme::edit::background_layer(content)
        .and_then(|i| content.layers.get(i))
        .map(|layer| layer.id.clone());
    let pictures = content
        .layers
        .iter()
        .chain(content.masters.iter().flat_map(|m| m.layers.iter()))
        .filter(|layer| layer.layer_type == LayerType::Image)
        .filter(|layer| Some(&layer.id) != background.as_ref())
        .map(|layer| SlideArea {
            id: layer.id.clone(),
            name: layer
                .name
                .clone()
                .unwrap_or_else(|| layer.id.as_str().to_owned()),
            placeholder: None,
            picture: true,
        });
    words_layers(content)
        .into_iter()
        .map(text)
        .chain(
            text_layers(content)
                .into_iter()
                .filter(|layer| layer.placeholder == Some(Placeholder::Copyright))
                .map(text),
        )
        .chain(pictures)
        .collect()
}

/// What the Insert tab adds: a text layer filled by `placeholder`, or a
/// picture (`None`), as a logo in the corner or larger in the middle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Insert {
    /// A text layer.
    Text(Placeholder),
    /// A small picture in the top corner.
    Logo,
    /// A picture in the middle.
    Picture,
}

impl Insert {
    /// The insert written as the ribbon names it (`title`, `logo`…).
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "logo" => Some(Self::Logo),
            "picture" => Some(Self::Picture),
            "lyrics" | "copyright" => None,
            other => {
                let placeholder = Placeholder::from(other);
                placeholder.is_known().then_some(Self::Text(placeholder))
            }
        }
    }

    /// Whether `content` may have another layer of this kind: a theme has
    /// at most one of each, except Fixed words and pictures, which may
    /// repeat. A logo is an image layer whose id starts `logo`.
    #[must_use]
    pub fn allowed_in(&self, content: &ThemeContent) -> bool {
        match self {
            Self::Text(Placeholder::Custom) | Self::Picture => true,
            Self::Text(placeholder) => !text_layers(content)
                .iter()
                .any(|layer| layer.placeholder.as_ref() == Some(placeholder)),
            Self::Logo => !content.all_layers().any(|layer| {
                layer.layer_type == LayerType::Image && layer.id.as_str().starts_with("logo")
            }),
        }
    }

    /// The id a new layer starts from.
    #[must_use]
    pub fn base_id(&self) -> &str {
        match self {
            Self::Text(placeholder) => placeholder.as_str(),
            Self::Logo => "logo",
            Self::Picture => "picture",
        }
    }

    /// Where the new layer goes, as the file writes a frame.
    #[must_use]
    pub fn frame(&self) -> Value {
        let corner = |x: &str, y: &str, w: f64, h: f64| {
            let edge = |anchor: &str, size: f64| match anchor {
                "start" => json!({"anchor": "start", "start": 0.02, "size": size}),
                "end" => json!({"anchor": "end", "end": 0.02, "size": size}),
                _ => json!({"anchor": "centre", "size": size}),
            };
            json!({"area": "safe", "x": edge(x, w), "y": edge(y, h)})
        };
        let from_standard =
            |placeholder: &Placeholder| standard_frame(Some(placeholder))["frame"].clone();
        match self {
            Self::Text(p @ (Placeholder::Title | Placeholder::Secondary)) => from_standard(p),
            Self::Text(Placeholder::SlideNumber) => corner("end", "end", 0.16, 0.07),
            Self::Text(Placeholder::Clock) => corner("end", "start", 0.16, 0.07),
            Self::Text(Placeholder::Next) => corner("centre", "end", 0.9, 0.1),
            Self::Text(_) => corner("start", "start", 0.4, 0.08),
            Self::Logo => corner("end", "start", 0.12, 0.12),
            Self::Picture => corner("centre", "centre", 0.4, 0.4),
        }
    }

    /// The new layer: `id`, named `name`, showing `asset` for a picture
    /// and `words` for fixed words.
    ///
    /// # Panics
    ///
    /// Never: the layer is built from known parts.
    #[must_use]
    pub fn layer(&self, id: &LayerId, name: &str, asset: Option<&str>, words: &str) -> Layer {
        let mut json = json!({
            "id": id.as_str(),
            "name": name,
            "frame": strip_nulls(self.frame()),
        });
        match self {
            Self::Text(placeholder) => {
                json["type"] = json!("text");
                json["placeholder"] = json!(placeholder.as_str());
                if *placeholder == Placeholder::Custom {
                    json["text"] = json!(words);
                }
                // Small areas shrink their words to fit.
                if !matches!(placeholder, Placeholder::Title | Placeholder::Secondary) {
                    json["fitting"] = json!({"mode": "shrink"});
                }
            }
            Self::Logo | Self::Picture => {
                json["type"] = json!("image");
                json["fit"] = json!("contain");
                if let Some(asset) = asset {
                    json["asset"] = json!(asset);
                    json["assetName"] = json!(name);
                }
            }
        }
        serde_json::from_value(json).expect("a layer the editor builds is well formed")
    }
}

/// Where a Reference or Footnotes area goes, making room in the body
/// text's area: the new area's frame, and the body area's id and change.
/// Reference takes the top of the safe area (10 % tall) and moves the body
/// area's top edge down; Footnotes goes just below the body area (12 %
/// tall) and moves its bottom edge up. `None` for other areas, or when the
/// body area isn't placed from the top in a way this can move.
#[must_use]
pub fn room_for(insert: &Insert, content: &ThemeContent) -> Option<(Value, LayerId, Value)> {
    let Insert::Text(placeholder) = insert else {
        return None;
    };
    if !matches!(placeholder, Placeholder::Reference | Placeholder::Footnotes) {
        return None;
    }
    let body = content
        .all_layers()
        .find(|layer| layer.props.placeholder.as_ref() == Some(&Placeholder::Lyrics))?;
    let y = body.props.frame.as_ref().and_then(|f| f.y.as_ref());
    let fraction = |length: Option<&opal_model::theme::Length>, standard: f64| match length {
        None => Some(standard),
        Some(opal_model::theme::Length::Fraction(v)) => Some(*v),
        Some(_) => None,
    };
    let from_top = y
        .and_then(|y| y.anchor.as_ref())
        .is_none_or(|a| *a == opal_model::theme::Anchor::Start);
    if !from_top || y.is_some_and(|y| y.end.is_some()) {
        return None;
    }
    let start = fraction(y.and_then(|y| y.start.as_ref()), 0.06)?;
    let size = fraction(y.and_then(|y| y.size.as_ref()), 0.7)?;
    let across = json!({"anchor": "centre", "size": 0.9});
    let (frame, start, size) = if *placeholder == Placeholder::Reference {
        let top = start.max(0.13);
        (
            json!({"area": "safe", "x": across, "y": {"anchor": "start", "start": 0.02, "size": 0.1}}),
            top,
            size - (top - start),
        )
    } else {
        let size = size - 0.12;
        (
            json!({"area": "safe", "x": across, "y": {"anchor": "start", "start": round(start + size, 4), "size": 0.12}}),
            start,
            size,
        )
    };
    if size < 0.2 {
        return None;
    }
    let change = json!({"frame": {"y": {"anchor": "start", "start": round(start, 4), "size": round(size, 4)}}});
    Some((frame, body.id.clone(), change))
}

fn strip_nulls(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k, strip_nulls(v)))
                .collect(),
        ),
        other => other,
    }
}

/// Whether the layer sits directly in the shared layers or a master (not
/// inside a group), so its box can be dragged.
#[must_use]
pub fn is_top_level(content: &ThemeContent, id: &LayerId) -> bool {
    content.layers.iter().any(|l| &l.id == id)
        || content
            .masters
            .iter()
            .any(|m| m.layers.iter().any(|l| &l.id == id))
}

/// A text layer's look as the inspector shows it: what is drawn, with
/// Opal's defaults where nothing sets a property.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "the inspector's switches")]
pub struct TextLook {
    /// The font family.
    pub font: String,
    /// Points, on a screen 1080 pixels high.
    pub size: f64,
    /// The text colour.
    pub colour: String,
    /// The weight, 1 to 1000.
    pub weight: f64,
    /// Italic.
    pub italic: bool,
    /// Capitals, drawn only.
    pub caps: Caps,
    /// Lines through the words: 0 none, 1 underline, 2 struck through.
    pub lines: usize,
    /// On the line, superscript or subscript.
    pub position: TextPosition,
    /// A multiple of the font size.
    pub line_height: f64,
    /// Percent of the font size.
    pub letter_spacing: f64,
    /// How lines sit across the box.
    pub align: Align,
    /// Where the block sits in the box.
    pub valign: VerticalAlign,
    /// Whether there is an outline.
    pub outline: bool,
    /// Percent of the font size.
    pub outline_width: f64,
    /// The outline's colour.
    pub outline_colour: String,
    /// Whether there is a shadow.
    pub shadow: bool,
    /// The shadow's colour.
    pub shadow_colour: String,
    /// Across, as a percentage of the font size.
    pub shadow_x: f64,
    /// Down, as a percentage of the font size.
    pub shadow_y: f64,
    /// How soft, as a percentage of the font size.
    pub shadow_blur: f64,
    /// How the text fits its box.
    pub fit: FitMode,
    /// Points, on a screen 1080 pixels high.
    pub fit_min: f64,
    /// Points, on a screen 1080 pixels high; `None` for no limit.
    pub fit_max: Option<f64>,
    /// One size for every slide of an item.
    pub consistent: bool,
}

/// Opal's default font, when nothing names one.
pub const DEFAULT_FONT: &str = "Inter";
const DEFAULT_SHADOW: (&str, f64, f64, f64) = ("#000000B3", 0.04, 0.04, 0.06);

/// The height, in pixels, of the screen a point is measured on.
pub const POINT_SCREEN: f64 = 1080.0;
/// Points to a pixel: 72 points to the inch, 96 pixels to the inch.
const POINTS_PER_PIXEL: f64 = 72.0 / 96.0;

/// A font size as a fraction of the screen's height, in points.
#[must_use]
pub fn points(fraction: f64) -> f64 {
    fraction * POINT_SCREEN * POINTS_PER_PIXEL
}

/// A font size in points, as a fraction of the screen's height.
#[must_use]
pub fn fraction_of_points(points: f64) -> f64 {
    points / (POINT_SCREEN * POINTS_PER_PIXEL)
}

fn points_of_height(length: Option<&Length>, canvas: Size, default: f64) -> f64 {
    let value = length.map_or(default * canvas.height, |l| {
        l.resolve(canvas.height, canvas)
    });
    round(points(value / canvas.height), 1)
}

/// Rounds to `places` decimal places.
#[must_use]
pub fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// The look of `layer` as laid out on `canvas`.
#[must_use]
pub fn text_look(layer: &ResolvedLayer, canvas: Size) -> TextLook {
    let format = layer.props.format.clone().unwrap_or_default();
    let fitting = layer.props.fitting.clone().unwrap_or_default();
    let outline = format.outline.clone().unwrap_or_default();
    let outline_width = outline.width.unwrap_or(0.0);
    let shadow = format.shadow.clone();
    let shadow_colour = shadow
        .as_ref()
        .and_then(|s| s.color.clone())
        .unwrap_or_else(|| DEFAULT_SHADOW.0.to_owned());
    let shadow_on = shadow.is_some()
        && opal_model::theme::Colour::parse(&shadow_colour).is_none_or(|c| c.a != 0);
    // A transparent colour is how a shadow is turned off, so the colour
    // shown while it is off is the one turning it on brings back.
    let shadow_colour = if !shadow_on
        && opal_model::theme::Colour::parse(&shadow_colour).is_some_and(|c| c.a == 0)
    {
        DEFAULT_SHADOW.0.to_owned()
    } else {
        shadow_colour
    };
    TextLook {
        font: format
            .font
            .clone()
            .unwrap_or_else(|| DEFAULT_FONT.to_owned()),
        size: points_of_height(format.size.as_ref(), canvas, 0.075),
        colour: format.color.clone().unwrap_or_else(|| "#FFFFFF".to_owned()),
        weight: format.weight.unwrap_or(400.0),
        italic: format.italic.unwrap_or(false),
        caps: format.caps.clone().unwrap_or(Caps::None),
        lines: if format.strikethrough == Some(true) {
            2
        } else {
            usize::from(format.underline == Some(true))
        },
        position: format.position.clone().unwrap_or(TextPosition::Normal),
        line_height: round(format.line_height.unwrap_or(1.2), 2),
        letter_spacing: round(format.letter_spacing.unwrap_or(0.0) * 100.0, 1),
        align: format.align.clone().unwrap_or(Align::Centre),
        valign: format
            .vertical_align
            .clone()
            .unwrap_or(VerticalAlign::Centre),
        outline: outline_width > 0.0,
        outline_width: round(outline_width * 100.0, 1),
        outline_colour: outline.color.unwrap_or_else(|| "#000000".to_owned()),
        shadow: shadow_on,
        shadow_colour,
        shadow_x: round(
            shadow
                .as_ref()
                .and_then(|s| s.x)
                .unwrap_or(DEFAULT_SHADOW.1)
                * 100.0,
            1,
        ),
        shadow_y: round(
            shadow
                .as_ref()
                .and_then(|s| s.y)
                .unwrap_or(DEFAULT_SHADOW.2)
                * 100.0,
            1,
        ),
        shadow_blur: round(
            shadow
                .as_ref()
                .and_then(|s| s.blur)
                .unwrap_or(DEFAULT_SHADOW.3)
                * 100.0,
            1,
        ),
        fit: fitting.mode.clone().unwrap_or(FitMode::Shrink),
        fit_min: points_of_height(fitting.min.as_ref(), canvas, 0.025),
        fit_max: fitting
            .max
            .as_ref()
            .map(|max| points_of_height(Some(max), canvas, 0.0)),
        consistent: fitting.consistent.unwrap_or(false),
    }
}

/// A number the inspector changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Number {
    /// The font size.
    Size,
    /// The distance between lines.
    LineHeight,
    /// The space between letters.
    LetterSpacing,
    /// The outline's width.
    OutlineWidth,
    /// The shadow's offset across.
    ShadowX,
    /// The shadow's offset down.
    ShadowY,
    /// The shadow's blur.
    ShadowBlur,
    /// The smallest the text may shrink to.
    FitMin,
    /// The largest the text may grow to.
    FitMax,
}

impl Number {
    /// The number named `key` in callbacks.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "size" => Self::Size,
            "line-height" => Self::LineHeight,
            "letter-spacing" => Self::LetterSpacing,
            "outline-width" => Self::OutlineWidth,
            "shadow-x" => Self::ShadowX,
            "shadow-y" => Self::ShadowY,
            "shadow-blur" => Self::ShadowBlur,
            "fit-min" => Self::FitMin,
            "fit-max" => Self::FitMax,
            _ => return None,
        })
    }

    /// The smallest and largest values the inspector allows.
    #[must_use]
    pub const fn range(self) -> (f64, f64) {
        match self {
            Self::Size | Self::FitMax => (MIN_POINTS, MAX_POINTS),
            Self::FitMin => (MIN_POINTS, MAX_POINTS / 2.0),
            Self::LineHeight => (0.6, 3.0),
            Self::LetterSpacing => (-20.0, 50.0),
            Self::OutlineWidth => (0.0, 30.0),
            Self::ShadowX | Self::ShadowY => (-50.0, 50.0),
            Self::ShadowBlur => (0.0, 50.0),
        }
    }
}

/// The layer change that sets `number` to `value` (in the inspector's
/// units). `look` supplies the rest of an outline or shadow that is being
/// turned on by the change.
#[must_use]
pub fn number_change(number: Number, value: f64, look: &TextLook) -> Value {
    let (low, high) = number.range();
    let value = value.clamp(low, high);
    let fraction = round(value / 100.0, 5);
    let size = round(fraction_of_points(value), 5);
    match number {
        Number::Size => json!({"format": {"size": size}}),
        Number::LineHeight => json!({"format": {"lineHeight": round(value, 3)}}),
        Number::LetterSpacing => json!({"format": {"letterSpacing": fraction}}),
        Number::OutlineWidth => json!({"format": {"outline": {
            "width": fraction, "color": look.outline_colour,
        }}}),
        Number::ShadowX | Number::ShadowY | Number::ShadowBlur => {
            let key = match number {
                Number::ShadowX => "x",
                Number::ShadowY => "y",
                _ => "blur",
            };
            let mut shadow = shadow_json(look);
            shadow[key] = json!(fraction);
            json!({"format": {"shadow": shadow}})
        }
        Number::FitMin => json!({"fitting": {"min": size}}),
        Number::FitMax => json!({"fitting": {"max": size}}),
    }
}

fn shadow_json(look: &TextLook) -> Value {
    json!({
        "color": look.shadow_colour,
        "x": round(look.shadow_x / 100.0, 5),
        "y": round(look.shadow_y / 100.0, 5),
        "blur": round(look.shadow_blur / 100.0, 5),
    })
}

/// The layer change that turns a switch on or off.
#[must_use]
pub fn flag_change(key: &str, on: bool, look: &TextLook) -> Option<Value> {
    Some(match key {
        "italic" => json!({"format": {"italic": on}}),
        "outline" => {
            if on {
                let width = if look.outline_width > 0.0 {
                    look.outline_width
                } else {
                    4.0
                };
                json!({"format": {"outline": {
                    "width": round(width / 100.0, 5), "color": look.outline_colour,
                }}})
            } else {
                json!({"format": {"outline": {"width": 0}}})
            }
        }
        "shadow" => {
            if on {
                let mut look = look.clone();
                if opal_model::theme::Colour::parse(&look.shadow_colour).is_some_and(|c| c.a == 0) {
                    DEFAULT_SHADOW.0.clone_into(&mut look.shadow_colour);
                }
                json!({"format": {"shadow": shadow_json(&look)}})
            } else {
                // A transparent shadow turns off one the theme sets.
                json!({"format": {"shadow": {"color": "#00000000"}}})
            }
        }
        "consistent" => json!({"fitting": {"consistent": on}}),
        "max" => {
            if on {
                json!({"fitting": {"max": round(fraction_of_points(look.size * 1.5), 5)}})
            } else {
                json!({"fitting": {"max": null}})
            }
        }
        _ => return None,
    })
}

/// The layer change that picks entry `index` of the list named `key`.
#[must_use]
pub fn choice_change(key: &str, index: usize, fonts: &[String], weights: &[f64]) -> Option<Value> {
    Some(match key {
        "font" => json!({"format": {"font": fonts.get(index)?}}),
        "weight" => json!({"format": {"weight": weights.get(index)?}}),
        "caps" => json!({"format": {"caps": (["none", "all", "small"]).get(index)?}}),
        "lines" if index < 3 => {
            json!({"format": {"underline": index == 1, "strikethrough": index == 2}})
        }
        "position" => {
            json!({"format": {"position": (["normal", "super", "sub"]).get(index)?}})
        }
        "align" => {
            json!({"format": {"align": (["start", "centre", "end", "justify"]).get(index)?}})
        }
        "valign" => json!({"format": {"verticalAlign": (["start", "centre", "end"]).get(index)?}}),
        "fit" => json!({"fitting": {"mode": (["fixed", "shrink", "fill"]).get(index)?}}),
        _ => return None,
    })
}

/// The theme change that sets `key` of `part` (`words-of-jesus`,
/// `headings`, `footnotes` or `section-label`) to `value`.
#[must_use]
pub fn part_change(part: &str, key: &str, value: Value) -> Option<Value> {
    let (group, name) = match part {
        "words-of-jesus" => ("bible", "wordsOfJesus"),
        "headings" => ("bible", "headings"),
        "footnotes" => ("bible", "footnotes"),
        "section-label" => ("song", "sectionLabel"),
        _ => return None,
    };
    let key = match key {
        "show" | "italic" | "rule" | "weight" | "font" | "caps" | "size" | "continued" => key,
        "color" | "colour" => "color",
        _ => return None,
    };
    let mut change = serde_json::Map::new();
    change.insert(key.to_owned(), value);
    Some(json!({ group: { name: Value::Object(change) } }))
}

/// The layer change that sets the colour named `key`.
#[must_use]
pub fn colour_change(key: &str, hex: &str, look: &TextLook) -> Option<Value> {
    Some(match key {
        "colour" => json!({"format": {"color": hex}}),
        "outline-colour" => {
            let width = if look.outline_width > 0.0 {
                look.outline_width
            } else {
                4.0
            };
            json!({"format": {"outline": {"color": hex, "width": round(width / 100.0, 5)}}})
        }
        "shadow-colour" => {
            let mut shadow = shadow_json(look);
            shadow["color"] = json!(hex);
            json!({"format": {"shadow": shadow}})
        }
        _ => return None,
    })
}

/// The place in `weights` nearest `weight`.
#[must_use]
pub fn weight_index(weights: &[f64], weight: f64) -> usize {
    weights
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (*a - weight).abs().total_cmp(&(*b - weight).abs()))
        .map_or(1, |(i, _)| i)
}

/// A colour as typed or chosen (`#RRGGBB` or `#RRGGBBAA`, with or without
/// `#`), with its opacity from 0 to 1 replacing any in the text, written
/// as the file writes colours.
#[must_use]
pub fn colour_with_alpha(text: &str, alpha: f64) -> Option<String> {
    let hex = text.trim().trim_start_matches('#');
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let base = hex[..6].to_ascii_uppercase();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=255"
    )]
    let alpha = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(if alpha == 255 {
        format!("#{base}")
    } else {
        format!("#{base}{alpha:02X}")
    })
}

/// The colour's opacity, 0 to 1.
#[must_use]
pub fn alpha_of(colour: &str) -> f64 {
    opal_model::theme::Colour::parse(colour).map_or(1.0, |c| f64::from(c.a) / 255.0)
}

/// Where a box is, as the inspector's position fields show it: percentages
/// of its area from the area's left and top, and its size.
#[must_use]
pub fn box_percent(rect: Rect, area: Rect) -> [f64; 4] {
    let pct = |v: f64, of: f64| {
        if of > 0.0 {
            round(v / of * 100.0, 1)
        } else {
            0.0
        }
    };
    [
        pct(rect.x - area.x, area.width),
        pct(rect.y - area.y, area.height),
        pct(rect.width, area.width),
        pct(rect.height, area.height),
    ]
}

/// The frame change that puts the layer's box at `rect` within `area` (both
/// in the same units). A box centred in its area is anchored to the
/// centre, one nearer an edge to that edge, so it keeps its place on
/// screens of other shapes. `resized` sets the box's size (and drops any
/// limits on it); a move keeps the size as the theme gives it, unless the
/// axis has none.
#[must_use]
pub fn frame_change(rect: Rect, area: Rect, resized: bool, layer: Option<&Layer>) -> Value {
    let frame = layer.and_then(|l| l.props.frame.as_ref());
    let x = axis_change(
        (rect.x, rect.width),
        (area.x, area.width),
        resized,
        frame.and_then(|f| f.x.as_ref()),
    );
    let y = axis_change(
        (rect.y, rect.height),
        (area.y, area.height),
        resized,
        frame.and_then(|f| f.y.as_ref()),
    );
    json!({"frame": {"x": x, "y": y}})
}

fn axis_change(
    (begin, size): (f64, f64),
    (origin, length): (f64, f64),
    resized: bool,
    now: Option<&Axis>,
) -> Value {
    if length <= 0.0 {
        return json!({});
    }
    let start = (begin - origin) / length;
    let end = (origin + length - begin - size) / length;
    let mut axis = serde_json::Map::new();
    if (start - end).abs() < 0.01 {
        axis.insert("anchor".into(), json!("centre"));
        axis.insert("start".into(), Value::Null);
        axis.insert("end".into(), Value::Null);
    } else if start < end {
        axis.insert("anchor".into(), json!("start"));
        axis.insert("start".into(), json!(round(start, 4)));
        axis.insert("end".into(), Value::Null);
    } else {
        axis.insert("anchor".into(), json!("end"));
        axis.insert("end".into(), json!(round(end, 4)));
        axis.insert("start".into(), Value::Null);
    }
    let sized = now.is_some_and(|a| a.size.is_some() && a.anchor != Some(Anchor::Stretch));
    if resized || !sized {
        axis.insert("size".into(), json!(round(size / length, 4)));
        axis.insert("min".into(), Value::Null);
        axis.insert("max".into(), Value::Null);
    }
    Value::Object(axis)
}

/// The frame a text layer of `placeholder` starts with, for Reset
/// position: Opal's usual place for the words, the footer or a title.
#[must_use]
pub fn standard_frame(placeholder: Option<&Placeholder>) -> Value {
    let frame = match placeholder {
        Some(Placeholder::Copyright) => json!({
            "area": "safe",
            "x": {"anchor": "centre", "size": 0.9},
            "y": {"anchor": "end", "end": 0.02, "size": 0.11},
        }),
        Some(Placeholder::Title) => json!({
            "area": "safe",
            "x": {"anchor": "centre", "size": 0.9},
            "y": {"anchor": "start", "start": 0.04, "size": 0.12},
        }),
        Some(Placeholder::Secondary) => json!({
            "area": "safe",
            "x": {"anchor": "centre", "size": 0.9},
            "y": {"anchor": "end", "end": 0.12, "size": 0.14},
        }),
        _ => json!({
            "area": "safe",
            "x": {"anchor": "centre", "size": 0.9, "max": {"h": 1.6}},
            "y": {"anchor": "start", "start": 0.06, "size": 0.7},
        }),
    };
    whole_frame(&frame)
}

/// The layer change that gives a layer the frame `frame` (as the file
/// writes one) in place of its own, clearing what `frame` leaves out.
#[must_use]
pub fn whole_frame(frame: &Value) -> Value {
    let mut change = json!({"area": null, "aspect": null,
        "x": {"anchor": null, "start": null, "end": null, "size": null, "min": null, "max": null},
        "y": {"anchor": null, "start": null, "end": null, "size": null, "min": null, "max": null}});
    merge_into(&mut change, frame);
    json!({"frame": change})
}

fn merge_into(target: &mut Value, from: &Value) {
    match (target, from) {
        (Value::Object(target), Value::Object(from)) => {
            for (key, value) in from {
                match target.get_mut(key) {
                    Some(existing) if existing.is_object() && value.is_object() => {
                        merge_into(existing, value);
                    }
                    _ => {
                        target.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (target, from) => *target = from.clone(),
    }
}

/// The directions a transition can take, as they are written.
#[must_use]
pub fn directions(kind: &TransitionType) -> &'static [&'static str] {
    match kind {
        TransitionType::Slide
        | TransitionType::Reveal
        | TransitionType::Wipe
        | TransitionType::Cover
        | TransitionType::Uncover
        | TransitionType::Glitter
        | TransitionType::Cube
        | TransitionType::Flip
        | TransitionType::Pan
        | TransitionType::FerrisWheel
        | TransitionType::Conveyor
        | TransitionType::Gallery => &DIRECTIONS,
        TransitionType::Zoom | TransitionType::Shred | TransitionType::FlyThrough => &ZOOMS,
        TransitionType::Split
        | TransitionType::Circle
        | TransitionType::Diamond
        | TransitionType::Box
        | TransitionType::Plus => &SPLITS,
        TransitionType::Blinds
        | TransitionType::Checkerboard
        | TransitionType::Bars
        | TransitionType::Comb
        | TransitionType::Window => &LYING,
        TransitionType::Doors => &STANDING,
        TransitionType::Strips => &CORNERS,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn transitions_go_under_their_headings() {
        use opal_model::theme::TransitionType as T;
        let group = |kind: T| super::TRANSITION_GROUPS[super::transition_group(&kind)];
        assert_eq!(group(T::Cut), "subtle");
        assert_eq!(group(T::FilmDissolve), "subtle");
        assert_eq!(group(T::Slide), "movement");
        assert_eq!(group(T::Zoom), "movement");
        assert_eq!(group(T::Pan), "movement");
        assert_eq!(group(T::Circle), "shapes");
        assert_eq!(group(T::Wheel), "shapes");
        assert_eq!(group(T::Blinds), "patterns");
        assert_eq!(group(T::Dissolve), "patterns");
        assert_eq!(group(T::Flash), "exciting");
        assert_eq!(group(T::Doors), "exciting");
        assert_eq!(group(T::FlyThrough), "exciting");
    }

    use super::*;

    fn evening() -> Item {
        opal_model::theme::default_starter()
    }

    #[test]
    fn finds_the_words_and_the_footer() {
        let item = evening();
        let content = content(&item).unwrap();
        assert_eq!(main_layer(content).unwrap().as_str(), "lyrics");
        assert_eq!(footer_layer(content).unwrap().as_str(), "copyright");
        assert!(
            words_layers(content)
                .iter()
                .all(|l| l.placeholder != Some(Placeholder::Copyright))
        );
        assert!(is_top_level(content, &LayerId::from("lyrics")));
    }

    #[test]
    fn areas_list_the_words_first_and_the_footer_after() {
        let item = evening();
        let content = content(&item).unwrap();
        let found = areas(content);
        assert_eq!(found.first().unwrap().id.as_str(), "lyrics");
        assert!(
            found
                .iter()
                .any(|a| a.placeholder == Some(Placeholder::Copyright))
        );
        assert!(!found.iter().any(|a| a.picture));
        assert!(
            found
                .iter()
                .all(|a| !a.removable(content) || a.placeholder != Some(Placeholder::Lyrics))
        );
    }

    #[test]
    fn inserted_layers_are_well_formed() {
        for key in [
            "title",
            "secondary",
            "slide-number",
            "custom",
            "clock",
            "next",
            "logo",
            "picture",
        ] {
            let insert = Insert::from_key(key).unwrap();
            let layer = insert.layer(
                &LayerId::from(insert.base_id()),
                key,
                Some("abc.png"),
                "Welcome",
            );
            assert!(layer.props.frame.is_some(), "{key}");
        }
        assert!(Insert::from_key("copyright").is_none());
        assert!(Insert::from_key("lyrics").is_none());
    }

    #[test]
    fn a_theme_without_a_footer_can_have_one() {
        let mut content = ThemeContent::basic();
        content
            .layers
            .retain(|layer| layer.props.placeholder != Some(Placeholder::Copyright));
        assert!(footer_layer(&content).is_none());
        let id = opal_model::theme::edit::free_layer_id(&content, "copyright");
        content.layers.push(new_footer(&id, "Footer"));
        assert_eq!(footer_layer(&content), Some(id.clone()));
        let layer = content.layer(&id).unwrap();
        assert_eq!(layer.layer_type, LayerType::Text);
        assert_ne!(layer.props.hidden, Some(true));
    }

    #[test]
    fn a_theme_has_one_of_each_kind_but_fixed_words_and_pictures() {
        let item = evening();
        let mut content = content(&item).unwrap().clone();
        for key in ["title", "custom", "logo", "picture"] {
            let insert = Insert::from_key(key).unwrap();
            assert!(insert.allowed_in(&content), "{key} before");
            let layer = insert.layer(&LayerId::from(insert.base_id()), key, None, "Welcome");
            content.layers.push(layer);
        }
        assert!(!Insert::from_key("title").unwrap().allowed_in(&content));
        assert!(!Insert::from_key("logo").unwrap().allowed_in(&content));
        assert!(Insert::from_key("custom").unwrap().allowed_in(&content));
        assert!(Insert::from_key("picture").unwrap().allowed_in(&content));
        assert!(Insert::from_key("clock").unwrap().allowed_in(&content));
    }

    #[test]
    fn points_are_measured_on_a_1080_screen() {
        assert!((points(1.0) - 810.0).abs() < 1e-9);
        assert!((fraction_of_points(810.0) - 1.0).abs() < 1e-9);
        assert!((fraction_of_points(points(0.075)) - 0.075).abs() < 1e-12);
    }

    #[test]
    fn colours_take_their_opacity() {
        assert_eq!(colour_with_alpha("ffd36e", 1.0).as_deref(), Some("#FFD36E"));
        assert_eq!(
            colour_with_alpha("#000000ff", 0.7).as_deref(),
            Some("#000000B3")
        );
        assert_eq!(colour_with_alpha("red", 1.0), None);
        assert!((alpha_of("#000000B3") - 0.702).abs() < 0.01);
    }

    #[test]
    fn a_centred_box_stays_centred_and_others_hold_their_edge() {
        let area = Rect {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 500.0,
        };
        let centred = Rect {
            x: 100.0,
            y: 50.0,
            width: 800.0,
            height: 100.0,
        };
        let change = frame_change(centred, area, true, None);
        assert_eq!(change["frame"]["x"]["anchor"], json!("centre"));
        assert_eq!(change["frame"]["x"]["size"], json!(0.8));
        assert_eq!(change["frame"]["y"]["anchor"], json!("start"));
        assert_eq!(change["frame"]["y"]["start"], json!(0.1));

        let low = Rect {
            x: 100.0,
            y: 400.0,
            width: 300.0,
            height: 50.0,
        };
        let change = frame_change(low, area, false, None);
        assert_eq!(change["frame"]["y"]["anchor"], json!("end"));
        assert_eq!(change["frame"]["y"]["end"], json!(0.1));
        assert_eq!(change["frame"]["y"]["start"], Value::Null);
        // An axis with no size gets one, even when only moved.
        assert_eq!(change["frame"]["x"]["size"], json!(0.3));
    }

    #[test]
    fn dragging_the_words_round_trips_through_the_layout() {
        let mut item = evening();
        let canvas = Size {
            width: 1920.0,
            height: 1080.0,
        };
        let area = Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let wanted = Rect {
            x: 192.0,
            y: 540.0,
            width: 960.0,
            height: 270.0,
        };
        let layer = content(&item)
            .unwrap()
            .layer(&LayerId::from("lyrics"))
            .cloned();
        let change = frame_change(wanted, area, true, layer.as_ref());
        let content = opal_model::theme::edit::content_mut(&mut item).unwrap();
        opal_model::theme::edit::change_layer(content, "lyrics", &change).unwrap();
        let frame = content
            .layer(&LayerId::from("lyrics"))
            .unwrap()
            .props
            .frame
            .clone()
            .unwrap();
        // The theme's area (the safe area) is the canvas here.
        let x = opal_model::theme::layout::place_axis(frame.x.as_ref(), 0.0, 1920.0, canvas);
        let y = opal_model::theme::layout::place_axis(frame.y.as_ref(), 0.0, 1080.0, canvas);
        assert!(
            (x.0 - 192.0).abs() < 1.0 && (x.1 - 960.0).abs() < 1.0,
            "{x:?}"
        );
        assert!(
            (y.0 - 540.0).abs() < 1.0 && (y.1 - 270.0).abs() < 1.0,
            "{y:?}"
        );
    }

    #[test]
    fn switches_and_numbers_write_the_format() {
        let item = evening();
        let canvas = Size {
            width: 1920.0,
            height: 1080.0,
        };
        let resolved = opal_render_free_layout(&item, canvas);
        let look = text_look(&resolved, canvas);
        assert_eq!(look.font, "Inter");
        // 7.2% of the screen's shorter side is 77.76 pixels at 1080,
        // 58.3 points.
        assert!((look.size - 58.3).abs() < 0.01, "{}", look.size);
        assert!(look.shadow);
        assert!(!look.outline);
        let on = flag_change("outline", true, &look).unwrap();
        assert_eq!(on["format"]["outline"]["width"], json!(0.04));
        let off = flag_change("shadow", false, &look).unwrap();
        assert_eq!(off["format"]["shadow"]["color"], json!("#00000000"));
        // 48 points is 64 pixels on a screen 1080 high.
        assert_eq!(
            number_change(Number::Size, 48.0, &look),
            json!({"format": {"size": 0.05926}})
        );
        assert_eq!(
            number_change(Number::FitMin, 1.0, &look),
            json!({"fitting": {"min": round(fraction_of_points(MIN_POINTS), 5)}})
        );
        // Out of range is held in range.
        assert_eq!(
            number_change(Number::LineHeight, 9.0, &look),
            json!({"format": {"lineHeight": 3.0}})
        );
        assert_eq!(
            choice_change("valign", 2, &[], &[]).unwrap(),
            json!({"format": {"verticalAlign": "end"}})
        );
        let weights = [300.0, 400.0, 500.0, 600.0, 700.0];
        assert_eq!(weight_index(&weights, 600.0), 3);
        assert_eq!(weight_index(&[400.0, 700.0], 600.0), 1);
        assert_eq!(
            choice_change("weight", 1, &[], &weights).unwrap(),
            json!({"format": {"weight": 400.0}})
        );
        assert_eq!(weight_name(650.0), "bold");
        assert_eq!(weight_name(100.0), "thin");
    }

    #[test]
    fn the_standard_frame_replaces_the_whole_frame() {
        let mut item = evening();
        let content = opal_model::theme::edit::content_mut(&mut item).unwrap();
        opal_model::theme::edit::change_layer(
            content,
            "lyrics",
            &json!({"frame": {"aspect": 2, "x": {"anchor": "start", "start": 0.3}}}),
        )
        .unwrap();
        opal_model::theme::edit::change_layer(
            content,
            "lyrics",
            &standard_frame(Some(&Placeholder::Lyrics)),
        )
        .unwrap();
        let frame = serde_json::to_value(
            content
                .layer(&LayerId::from("lyrics"))
                .unwrap()
                .props
                .frame
                .as_ref()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            frame,
            json!({"area": "safe", "x": {"anchor": "centre", "size": 0.9, "max": {"h": 1.6}},
                   "y": {"anchor": "start", "start": 0.06, "size": 0.7}})
        );
    }

    /// The lyrics layer of `item` laid out on `canvas`, with the model's
    /// layout alone.
    fn opal_render_free_layout(item: &Item, canvas: Size) -> ResolvedLayer {
        use opal_model::theme::{Canvas, Target, Theme, lay_out};
        let theme = Theme::from_item(item).unwrap();
        let song = Item::from_slice(
            br#"{"format": "opal-item", "version": 1, "id": "0193b6c2-6d1e-7c55-9a0e-000000000001",
                "kind": "song", "title": "Song", "content": {"sections": []}}"#,
        )
        .unwrap()
        .item;
        let resolved = lay_out(
            theme,
            &Target::item(&song),
            &Canvas::new(canvas.width, canvas.height),
        );
        resolved.layer(&LayerId::from("lyrics")).unwrap().clone()
    }
}
