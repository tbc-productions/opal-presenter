//! Changing a theme one property at a time: what the theme editor and the
//! `theme.*` commands do to a theme item.
//!
//! Changes are written like the item format's own [changes to a
//! theme](../../../docs/format/theme.md#how-changes-merge): a property a
//! change sets replaces the one there, and the objects that group
//! properties (`frame`, `frame.x`, `format`, `format.outline`, `fitting`…)
//! merge member by member, so setting `format.size` keeps the colour. One
//! thing differs from items' changes: `null` here **removes** the property,
//! so the layer follows the theme (or Opal's default) again.
//!
//! The background is the one place where a change adds or removes a layer:
//! a theme's background is its canvas colour and, for a gradient, picture
//! or video, its lowest shared layer ([`background_layer`]).

use serde_json::{Map, Value};

use crate::ids::AssetRef;
use crate::item::{Body, Item};
use crate::names::named_enum;

use super::ThemeContent;
use super::geometry::Colour;
use super::layer::{
    Focus, Gradient, GradientStop, GradientType, Layer, LayerId, LayerType, MediaFit, ShapeKind,
};
use super::overrides::BackgroundChange;

/// Why a change could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The item is not a theme.
    NotTheme,
    /// The theme has no layer with this id.
    NoLayer(String),

    /// A property that cannot be changed this way (`id`, `type`, `layers`,
    /// or an unknown theme property).
    Property(String),
    /// The change has the wrong shape, as the format describes it.
    Shape(String),
    /// A colour that is not `#RRGGBB` or `#RRGGBBAA`.
    Colour(String),
    /// A background of this kind needs this.
    Needs(&'static str),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotTheme => f.write_str("the item is not a theme"),
            Self::NoLayer(id) => write!(f, "the theme has no layer {id:?}"),

            Self::Property(key) => write!(f, "{key:?} can't be changed this way"),
            Self::Shape(why) => write!(f, "the change is not shaped as the format says: {why}"),
            Self::Colour(text) => write!(f, "{text:?} is not a colour like #RRGGBB"),
            Self::Needs(what) => write!(f, "this background needs {what}"),
        }
    }
}

impl std::error::Error for EditError {}

/// The property groups of a layer that merge member by member.
const LAYER_GROUPS: [&str; 8] = [
    "frame",
    "frame.x",
    "frame.y",
    "format",
    "format.outline",
    "format.shadow",
    "fitting",
    "stroke",
];

/// The theme-wide properties a change may set, and their groups.
const THEME_KEYS: [&str; 8] = [
    "for",
    "palette",
    "background",
    "format",
    "fitting",
    "transition",
    "bible",
    "song",
];
const THEME_GROUPS: [&str; 11] = [
    "palette",
    "format",
    "format.outline",
    "format.shadow",
    "fitting",
    "bible",
    "bible.wordsOfJesus",
    "bible.headings",
    "bible.footnotes",
    "song",
    "song.sectionLabel",
];

/// Applies `changes` over `target`: `null` removes a property, members of
/// the groups in `groups` merge, and everything else replaces whole.
/// Groups left empty are removed.
fn merge(
    target: &mut Map<String, Value>,
    changes: &Map<String, Value>,
    path: &str,
    groups: &[&str],
) {
    for (key, change) in changes {
        let here = if path.is_empty() {
            key.clone()
        } else {
            format!("{path}.{key}")
        };
        match change {
            Value::Null => {
                target.remove(key);
            }
            Value::Object(members) if groups.contains(&here.as_str()) => {
                let entry = target
                    .entry(key.clone())
                    .or_insert_with(|| Value::Object(Map::new()));
                if !entry.is_object() {
                    *entry = Value::Object(Map::new());
                }
                if let Value::Object(inner) = entry {
                    merge(inner, members, &here, groups);
                    if inner.is_empty() {
                        target.remove(key);
                    }
                }
            }
            other => {
                target.insert(key.clone(), other.clone());
            }
        }
    }
}

fn object(changes: &Value) -> Result<&Map<String, Value>, EditError> {
    changes
        .as_object()
        .ok_or_else(|| EditError::Shape("changes are a JSON object".into()))
}

fn shape(error: &serde_json::Error) -> EditError {
    EditError::Shape(error.to_string())
}

/// The theme in `item`, to change.
///
/// # Errors
///
/// When the item is not a theme.
pub fn content_mut(item: &mut Item) -> Result<&mut ThemeContent, EditError> {
    match &mut item.body {
        Body::Theme { content, .. } => Ok(content),
        _ => Err(EditError::NotTheme),
    }
}

/// Changes the theme's own settings: `for` (the items that may choose
/// it), `bible` and `song` (how passages' and songs' parts look),
/// `background` (the canvas colour), `format` and `fitting` (for every
/// text layer) and `transition`.
///
/// # Errors
///
/// When `changes` is not an object, names another property, or does not
/// have the shape the format gives.
pub fn change_theme(content: &mut ThemeContent, changes: &Value) -> Result<(), EditError> {
    let changes = object(changes)?;
    if let Some(key) = changes.keys().find(|k| !THEME_KEYS.contains(&k.as_str())) {
        return Err(EditError::Property(key.clone()));
    }
    if let Some(Value::String(colour)) = changes.get("background") {
        check_colour(colour)?;
    }
    // The palette holds colours themselves, not other colours' names.
    if let Some(Value::Object(palette)) = changes.get("palette") {
        for colour in palette.values().filter_map(Value::as_str) {
            if !crate::text::is_colour(colour) {
                return Err(EditError::Colour(colour.to_owned()));
            }
        }
    }
    let Value::Object(mut json) = serde_json::to_value(&*content).map_err(|e| shape(&e))? else {
        return Err(EditError::Shape("a theme is an object".into()));
    };
    merge(&mut json, changes, "", &THEME_GROUPS);
    *content = serde_json::from_value(Value::Object(json)).map_err(|e| shape(&e))?;
    Ok(())
}

/// Changes one layer, wherever it is (the shared layers, a master's, or in
/// a group), by its id.
///
/// # Errors
///
/// When there is no such layer, or `changes` names `id`,
/// `type` or `layers`, or does not have the shape the format gives.
pub fn change_layer(
    content: &mut ThemeContent,
    layer: &str,
    changes: &Value,
) -> Result<(), EditError> {
    let changes = object(changes)?;
    if let Some(key) = changes
        .keys()
        .find(|k| matches!(k.as_str(), "id" | "type" | "layers"))
    {
        return Err(EditError::Property(key.clone()));
    }
    let id = LayerId::from(layer);
    if content.layer(&id).is_none() {
        return Err(EditError::NoLayer(layer.to_owned()));
    }

    let target = layer_mut(content, &id).ok_or_else(|| EditError::NoLayer(layer.to_owned()))?;
    let Value::Object(mut json) = serde_json::to_value(&*target).map_err(|e| shape(&e))? else {
        return Err(EditError::Shape("a layer is an object".into()));
    };
    merge(&mut json, changes, "", &LAYER_GROUPS);
    *target = serde_json::from_value(Value::Object(json)).map_err(|e| shape(&e))?;
    Ok(())
}

/// The layer with `id`, to change, wherever it is.
pub fn layer_mut<'a>(content: &'a mut ThemeContent, id: &LayerId) -> Option<&'a mut Layer> {
    fn find<'a>(layers: &'a mut [Layer], id: &LayerId) -> Option<&'a mut Layer> {
        for layer in layers {
            if &layer.id == id {
                return Some(layer);
            }
            if let Some(found) = find(&mut layer.layers, id) {
                return Some(found);
            }
        }
        None
    }
    if let Some(found) = find(&mut content.layers, id) {
        return Some(found);
    }
    content
        .masters
        .iter_mut()
        .find_map(|master| find(&mut master.layers, id))
}

/// An id no layer in the theme has yet, from `base` (`title`, then
/// `title-2`, `title-3`…).
#[must_use]
pub fn free_layer_id(content: &ThemeContent, base: &str) -> LayerId {
    let taken = |id: &str| {
        content
            .all_layers()
            .any(|l| l.walk().any(|l| l.id.as_str() == id))
    };
    if !taken(base) {
        return LayerId::from(base);
    }
    // One more than there are layers is always free.
    let count = content
        .all_layers()
        .map(|l| l.walk().count())
        .sum::<usize>();
    (2..=count + 2)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken(id))
        .map_or_else(|| LayerId::from(base), |id| LayerId::from(id.as_str()))
}

/// Adds `layer` over the theme's shared layers, so every layout shows it.
///
/// # Errors
///
/// When the theme already has a layer with its id.
pub fn add_layer(content: &mut ThemeContent, layer: Layer) -> Result<(), EditError> {
    if content.layer(&layer.id).is_some() {
        return Err(EditError::Shape(format!(
            "a layer is already called {}",
            layer.id.as_str()
        )));
    }
    content.layers.push(layer);
    Ok(())
}

/// Takes the layer with `id` out of the theme, wherever it is, with the
/// layouts' changes to it.
///
/// # Errors
///
/// When there is no such layer.
pub fn remove_layer(content: &mut ThemeContent, id: &LayerId) -> Result<(), EditError> {
    fn take(layers: &mut Vec<Layer>, id: &LayerId) -> bool {
        let before = layers.len();
        layers.retain(|layer| &layer.id != id);
        before != layers.len() || layers.iter_mut().any(|layer| take(&mut layer.layers, id))
    }
    let mut found = take(&mut content.layers, id);
    for master in &mut content.masters {
        found |= take(&mut master.layers, id);
        master.layer_overrides.remove(id);
    }
    if found {
        Ok(())
    } else {
        Err(EditError::NoLayer(id.as_str().to_owned()))
    }
}

fn check_colour(text: &str) -> Result<(), EditError> {
    if super::is_theme_colour(text) {
        Ok(())
    } else {
        Err(EditError::Colour(text.to_owned()))
    }
}

/// What to store for a background colour: with a palette, the colour
/// becomes the palette's Background and the theme names it, so the two
/// stay one value.
fn linked_background(content: &mut ThemeContent, colour: String) -> String {
    match content.palette.as_mut() {
        Some(palette) if crate::text::is_colour(&colour) => {
            palette.background = Some(colour);
            super::PaletteKey::Background.as_str().to_owned()
        }
        _ => colour,
    }
}

named_enum! {
    /// What a theme's background is.
    pub enum BackgroundKind {
        /// A plain colour.
        Colour = "colour",
        /// A linear or radial gradient.
        Gradient = "gradient",
        /// A picture.
        Picture = "picture",
        /// A video.
        Video = "video",
        /// A live feed: a camera or capture device, or a network stream.
        Feed = "feed",
        /// Nothing: transparent, for keying over cameras.
        Transparent = "transparent",
    }
}

/// A theme's background, as the theme editor shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Background {
    /// What it is.
    pub kind: BackgroundKind,
    /// The canvas colour (under a picture or video, and what shows while
    /// a video starts).
    pub colour: Option<String>,
    /// A gradient's colours and direction.
    pub gradient: Option<Gradient>,
    /// A picture or video file.
    pub asset: Option<AssetRef>,
    /// How a picture or video fills the screen.
    pub fit: Option<MediaFit>,
    /// The point of a picture or video to keep in view.
    pub focus: Option<Focus>,
    /// What the picture or video is called, as it was chosen.
    pub asset_name: Option<String>,
    /// A video's part to play: from `start` seconds in to `end` (each
    /// `None` for the start or end of the clip).
    pub start: Option<f64>,
    /// See `start`.
    pub end: Option<f64>,
    /// A live feed's camera or capture device, by name.
    pub device: Option<String>,
    /// A live feed's network stream address.
    pub url: Option<String>,
    /// A live feed's NDI source, by name.
    pub ndi: Option<String>,
}

impl Background {
    /// A background of `kind` with nothing else set.
    #[must_use]
    pub const fn new(kind: BackgroundKind) -> Self {
        Self {
            kind,
            colour: None,
            gradient: None,
            asset: None,
            asset_name: None,
            fit: None,
            focus: None,
            start: None,
            end: None,
            device: None,
            url: None,
            ndi: None,
        }
    }
}

const TRANSPARENT: &str = "#00000000";

/// The position of the theme's background layer in its shared layers: the
/// lowest shared layer when it is a gradient, picture or video that covers
/// the whole canvas (no frame).
#[must_use]
pub fn background_layer(content: &ThemeContent) -> Option<usize> {
    let layer = content.layers.first()?;
    let covers = layer.props.frame.is_none() && layer.layers.is_empty();
    let kind = match layer.layer_type {
        LayerType::Image | LayerType::Video => true,
        LayerType::Shape => {
            matches!(layer.props.shape, None | Some(ShapeKind::Rectangle))
                && layer.props.fill.is_some()
                && layer.props.stroke.is_none()
        }
        _ => false,
    };
    (covers && kind).then_some(0)
}

/// The theme's background, its colours as `#RRGGBB` (palette keys looked
/// up).
#[must_use]
pub fn background(content: &ThemeContent) -> Background {
    let mut found = stored_background(content);
    let hex = |text: &str| {
        content
            .colour(text)
            .map_or_else(|| text.to_owned(), |c| c.to_string())
    };
    found.colour = found.colour.as_deref().map(hex);
    if let Some(gradient) = found.gradient.as_mut() {
        for stop in &mut gradient.stops {
            stop.color = hex(&stop.color);
        }
    }
    found
}

/// The theme's background as it is written.
fn stored_background(content: &ThemeContent) -> Background {
    let colour = content.background.clone();
    let transparent = colour
        .as_deref()
        .and_then(Colour::parse)
        .is_some_and(|c| c.a == 0);
    let Some(layer) = background_layer(content).and_then(|i| content.layers.get(i)) else {
        let kind = if transparent {
            BackgroundKind::Transparent
        } else {
            BackgroundKind::Colour
        };
        return Background {
            colour,
            ..Background::new(kind)
        };
    };
    let props = &layer.props;
    match layer.layer_type {
        LayerType::Shape => match &props.fill {
            Some(super::Paint::Gradient(gradient)) => Background {
                colour,
                gradient: Some(gradient.clone()),
                ..Background::new(BackgroundKind::Gradient)
            },
            Some(super::Paint::Colour(fill)) => Background {
                colour: Some(fill.clone()),
                ..Background::new(BackgroundKind::Colour)
            },
            None => Background {
                colour,
                ..Background::new(BackgroundKind::Colour)
            },
        },
        LayerType::Video if props.is_feed() => Background {
            colour,
            fit: props.fit.clone(),
            focus: props.focus.clone(),
            device: props.device.clone().filter(|d| !d.trim().is_empty()),
            url: props.url.clone().filter(|u| !u.trim().is_empty()),
            ndi: props.ndi.clone().filter(|n| !n.trim().is_empty()),
            ..Background::new(BackgroundKind::Feed)
        },
        _ => Background {
            colour,
            asset: props.asset.clone(),
            asset_name: props.asset_name.clone(),
            fit: props.fit.clone(),
            focus: props.focus.clone(),
            start: props.start.filter(|_| layer.layer_type == LayerType::Video),
            end: props.end.filter(|_| layer.layer_type == LayerType::Video),
            ..Background::new(if layer.layer_type == LayerType::Video {
                BackgroundKind::Video
            } else {
                BackgroundKind::Picture
            })
        },
    }
}

/// A gradient to start from: the colour at the top fading to black.
#[must_use]
pub fn starting_gradient(top: &str) -> Gradient {
    Gradient {
        gradient_type: GradientType::Linear,
        angle: Some(180.0),
        centre: None,
        radius: None,
        stops: vec![
            GradientStop {
                at: 0.0,
                color: top.to_owned(),
                extra: crate::Extra::new(),
            },
            GradientStop {
                at: 1.0,
                color: "#000000".to_owned(),
                extra: crate::Extra::new(),
            },
        ],
        animation: None,
        extra: crate::Extra::new(),
    }
}

/// Makes the theme's background `wanted`. What `wanted` leaves unset is
/// kept from the background there now where it makes sense (a picture's
/// fit when another picture is chosen, the canvas colour under a
/// gradient). A colour or transparent background removes the background
/// layer (and every change to it); a gradient, picture or video changes the
/// layer in place, keeping its id, name, opacity and filters, or adds one
/// at the bottom. The item's `assets` are brought up to date.
///
/// # Errors
///
/// When the item is not a theme, a colour is malformed, or a picture or
/// video has no file and there was none before.
pub fn set_background(item: &mut Item, wanted: Background) -> Result<(), EditError> {
    set_content_background(content_mut(item)?, wanted)?;
    refresh_assets(item);
    Ok(())
}

/// Takes away what only a video has.
fn no_video(props: &mut super::LayerProps) {
    props.looped = None;
    props.muted = None;
    props.start = None;
    props.end = None;
    props.device = None;
    props.url = None;
    props.ndi = None;
}

/// The part of a video to play: kept for the same video (unless `wanted`
/// sets one), as `wanted` sets it for another.
fn video_part(
    now: (Option<f64>, Option<f64>),
    wanted: (Option<f64>, Option<f64>),
    same_file: bool,
) -> (Option<f64>, Option<f64>) {
    if same_file && wanted == (None, None) {
        now
    } else {
        wanted
    }
}

/// Makes the background of `content` `wanted`, as [`set_background`] does,
/// leaving the item's `assets` to the caller.
///
/// # Errors
///
/// When a colour is malformed, or a picture or video has no file and there
/// was none before.
#[allow(
    clippy::too_many_lines,
    reason = "one kind of background after another"
)]
pub fn set_content_background(
    content: &mut ThemeContent,
    wanted: Background,
) -> Result<(), EditError> {
    let now = background(content);
    if let Some(colour) = &wanted.colour {
        check_colour(colour)?;
    }
    if let Some(gradient) = &wanted.gradient {
        for stop in &gradient.stops {
            check_colour(&stop.color)?;
        }
    }
    let index = background_layer(content);
    match wanted.kind {
        BackgroundKind::Colour | BackgroundKind::Transparent => {
            let colour = if wanted.kind == BackgroundKind::Transparent {
                TRANSPARENT.to_owned()
            } else {
                let opaque = |c: &String| Colour::parse(c).is_some_and(|c| c.a != 0);
                wanted
                    .colour
                    .or_else(|| now.colour.clone().filter(opaque))
                    .or_else(|| {
                        now.gradient
                            .as_ref()
                            .and_then(|g| g.stops.first())
                            .map(|s| s.color.clone())
                    })
                    .unwrap_or_else(|| "#000000".to_owned())
            };
            let colour = if wanted.kind == BackgroundKind::Transparent {
                colour
            } else {
                linked_background(content, colour)
            };
            content.background = Some(colour.clone());
            // A coloured shape (with its own filters, such as a paper
            // grain) takes the colour; anything else gives way to it.
            let shape = index.filter(|&i| {
                wanted.kind == BackgroundKind::Colour
                    && content.layers.get(i).is_some_and(|layer| {
                        layer.layer_type == LayerType::Shape
                            && matches!(layer.props.fill, Some(super::Paint::Colour(_)))
                    })
            });
            if let Some(i) = shape {
                content.layers[i].props.fill = Some(super::Paint::Colour(colour));
            } else if let Some(index) = index {
                remove_shared_layer(content, index);
            }
        }
        BackgroundKind::Gradient => {
            if let Some(colour) = wanted.colour {
                content.background = Some(linked_background(content, colour));
            }
            let gradient = wanted.gradient.or(now.gradient).unwrap_or_else(|| {
                starting_gradient(
                    now.colour
                        .as_deref()
                        .filter(|c| Colour::parse(c).is_some_and(|c| c.a != 0))
                        .unwrap_or("#24426B"),
                )
            });
            let layer = background_layer_mut(content, index, LayerType::Shape);
            let props = &mut layer.props;
            props.shape = Some(ShapeKind::Rectangle);
            props.fill = Some(super::Paint::Gradient(gradient));
            props.stroke = None;
            props.radius = None;
            props.asset = None;
            props.asset_name = None;
            props.fit = None;
            props.focus = None;
            no_video(props);
        }
        BackgroundKind::Picture | BackgroundKind::Video => {
            if let Some(colour) = wanted.colour {
                content.background = Some(linked_background(content, colour));
            }
            let same_kind = now.kind == wanted.kind;
            let asset = wanted
                .asset
                .or_else(|| now.asset.clone())
                .ok_or(EditError::Needs("a file"))?;
            let fit = wanted.fit.or(now.fit);
            let focus = if same_kind && wanted.focus.is_none() {
                now.focus
            } else {
                wanted.focus
            };
            let same_file = same_kind && now.asset.as_ref() == Some(&asset);
            // The name goes with the file: kept for the same one, as given
            // for another.
            let asset_name = if now.asset.as_ref() == Some(&asset) && wanted.asset_name.is_none() {
                now.asset_name.clone()
            } else {
                wanted.asset_name.clone()
            };
            let (start, end) =
                video_part((now.start, now.end), (wanted.start, wanted.end), same_file);
            let layer_type = if wanted.kind == BackgroundKind::Video {
                LayerType::Video
            } else {
                LayerType::Image
            };
            let layer = background_layer_mut(content, index, layer_type);
            let props = &mut layer.props;
            props.shape = None;
            props.fill = None;
            props.stroke = None;
            props.radius = None;
            props.asset = Some(asset);
            props.asset_name = asset_name.filter(|n| !n.trim().is_empty());
            props.device = None;
            props.url = None;
            props.ndi = None;
            props.fit = fit;
            props.focus = focus;
            if layer.layer_type == LayerType::Video {
                props.start = start.filter(|s| s.is_finite() && *s > 0.0);
                props.end = end.filter(|e| e.is_finite() && *e > 0.0);
            } else {
                no_video(props);
            }
        }
        BackgroundKind::Feed => {
            if let Some(colour) = wanted.colour {
                content.background = Some(linked_background(content, colour));
            }
            let clean = |text: Option<String>| text.filter(|t| !t.trim().is_empty());
            // A camera, else a stream, else an NDI source: kept from the
            // feed there now when none is given.
            let (device, url, ndi) =
                match (clean(wanted.device), clean(wanted.url), clean(wanted.ndi)) {
                    (Some(device), _, _) => (Some(device), None, None),
                    (None, Some(url), _) => (None, Some(url), None),
                    (None, None, Some(ndi)) => (None, None, Some(ndi)),
                    (None, None, None) if now.kind == BackgroundKind::Feed => {
                        (now.device, now.url, now.ndi)
                    }
                    (None, None, None) => {
                        return Err(EditError::Needs("a camera, stream or NDI source"));
                    }
                };
            let fit = wanted.fit.or(now.fit);
            let focus = wanted.focus.or(now.focus);
            let layer = background_layer_mut(content, index, LayerType::Video);
            let props = &mut layer.props;
            props.shape = None;
            props.fill = None;
            props.stroke = None;
            props.radius = None;
            props.asset = None;
            props.asset_name = None;
            no_video(props);
            props.device = device;
            props.url = url;
            props.ndi = ndi;
            props.fit = fit;
            props.focus = focus;
        }
        BackgroundKind::Unknown(kind) => {
            return Err(EditError::Shape(format!(
                "{kind:?} is not a background (colour, gradient, picture, video, feed or transparent)"
            )));
        }
    }
    Ok(())
}

/// Applies an item's change to the background (merged over its levels)
/// to a copy of its theme: what the slides it covers are drawn with. A
/// change that can't be made (a picture with no file) leaves the theme's
/// background as it is.
pub fn apply_background_change(content: &mut ThemeContent, change: &BackgroundChange) {
    if let Some(kind) = &change.kind {
        let wanted = Background {
            kind: kind.clone(),
            colour: change.color.clone(),
            gradient: change.gradient.clone(),
            asset: change.asset.clone(),
            asset_name: change.asset_name.clone(),
            fit: change.fit.clone(),
            focus: change.focus.clone(),
            start: change.start,
            end: change.end,
            device: change.device.clone(),
            url: change.url.clone(),
            ndi: change.ndi.clone(),
        };
        let _ = set_content_background(content, wanted);
    } else {
        if let Some(colour) = &change.color {
            content.background = Some(colour.clone());
        }
        if let Some(index) = background_layer(content) {
            let layer = &mut content.layers[index];
            if matches!(layer.layer_type, LayerType::Image | LayerType::Video) {
                if change.fit.is_some() {
                    layer.props.fit.clone_from(&change.fit);
                }
                if change.focus.is_some() {
                    layer.props.focus.clone_from(&change.focus);
                }
                if layer.layer_type == LayerType::Video {
                    if change.start.is_some() {
                        layer.props.start = change.start.filter(|s| *s > 0.0);
                    }
                    if change.end.is_some() {
                        layer.props.end = change.end.filter(|e| *e > 0.0);
                    }
                }
            }
        }
    }
    if let Some(filters) = &change.filters
        && let Some(index) = background_layer(content)
    {
        content.layers[index].props.filters = Some(filters.clone());
    }
}

/// The background layer of `layer_type`, changed in place or added at the
/// bottom.
fn background_layer_mut(
    content: &mut ThemeContent,
    index: Option<usize>,
    layer_type: LayerType,
) -> &mut Layer {
    if let Some(index) = index {
        let layer = &mut content.layers[index];
        layer.layer_type = layer_type;
        return layer;
    }
    let mut id = "background".to_owned();
    let mut n = 2;
    while content.layer(&LayerId::from(id.as_str())).is_some() {
        id = format!("background-{n}");
        n += 1;
    }
    let mut layer = Layer::new(&id, layer_type);
    layer.name = Some("Background".to_owned());
    content.layers.insert(0, layer);
    &mut content.layers[0]
}

/// Removes a shared layer, and every change to it in masters.
fn remove_shared_layer(content: &mut ThemeContent, index: usize) {
    let layer = content.layers.remove(index);
    let ids: Vec<LayerId> = layer.walk().map(|l| l.id.clone()).collect();
    for master in &mut content.masters {
        for id in &ids {
            master.layer_overrides.remove(id);
        }
    }
}

/// Brings the item's `assets` up to date with what its theme uses (its
/// layers' media, every change to them, and its fonts' files).
pub fn refresh_assets(item: &mut Item) {
    let Body::Theme { content, .. } = &item.body else {
        return;
    };
    let used = content.assets_used();
    item.set_assets(&used);
}

#[cfg(test)]
mod tests {

    #[test]
    fn layers_are_added_once_and_taken_away() {
        let mut content = ThemeContent::default();
        let id = free_layer_id(&content, "title");
        assert_eq!(id.as_str(), "title");
        add_layer(&mut content, Layer::new("title", LayerType::Text)).unwrap();
        assert!(add_layer(&mut content, Layer::new("title", LayerType::Text)).is_err());
        assert_eq!(free_layer_id(&content, "title").as_str(), "title-2");
        remove_layer(&mut content, &id).unwrap();
        assert_eq!(content.layers, []);
        assert!(remove_layer(&mut content, &id).is_err());
    }

    use serde_json::json;

    use super::*;
    use crate::theme::{Paint, default_starter};

    fn evening() -> Item {
        default_starter()
    }

    fn content(item: &Item) -> &ThemeContent {
        item.body.theme().unwrap()
    }

    fn errors(item: &Item) -> Vec<String> {
        crate::validate::validate_item(item)
            .into_iter()
            .filter(|i| i.problem.severity() == crate::validate::Severity::Error)
            .map(|i| format!("{:?}", i.problem))
            .collect()
    }

    #[test]
    fn layer_changes_merge_groups_and_null_clears() {
        let mut item = evening();
        let theme = content_mut(&mut item).unwrap();
        change_layer(
            theme,
            "lyrics",
            &json!({"format": {"size": 0.06, "outline": {"width": 0.05, "color": "#000000"}}}),
        )
        .unwrap();
        change_layer(theme, "lyrics", &json!({"format": {"color": "#FFD36E"}})).unwrap();
        let layer = theme.layer(&LayerId::from("lyrics")).unwrap().clone();
        let format = layer.props.format.unwrap();
        assert_eq!(format.color.as_deref(), Some("#FFD36E"));
        assert_eq!(format.outline.unwrap().width, Some(0.05));
        // The frame was left alone.
        assert!(layer.props.frame.is_some());

        // Null removes a property, and an emptied group goes too.
        change_layer(
            theme,
            "lyrics",
            &json!({"format": {"outline": null, "size": null, "color": null}}),
        )
        .unwrap();
        let layer = theme.layer(&LayerId::from("lyrics")).unwrap();
        assert!(layer.props.format.is_none());
        assert_eq!(errors(&item), Vec::<String>::new());
    }

    #[test]
    fn a_length_replaces_whole() {
        let mut item = evening();
        let theme = content_mut(&mut item).unwrap();
        change_layer(theme, "lyrics", &json!({"format": {"size": {"w": 0.04}}})).unwrap();
        change_layer(theme, "lyrics", &json!({"format": {"size": {"h": 0.07}}})).unwrap();
        let layer = theme.layer(&LayerId::from("lyrics")).unwrap();
        assert_eq!(
            serde_json::to_value(layer.props.format.as_ref().unwrap().size.as_ref().unwrap())
                .unwrap(),
            json!({"h": 0.07})
        );
    }

    #[test]
    fn layer_changes_refuse_ids_types_and_strangers() {
        let mut item = evening();
        let theme = content_mut(&mut item).unwrap();
        assert_eq!(
            change_layer(theme, "lyrics", &json!({"type": "shape"})),
            Err(EditError::Property("type".into()))
        );
        assert_eq!(
            change_layer(theme, "nope", &json!({})),
            Err(EditError::NoLayer("nope".into()))
        );
        assert!(matches!(
            change_layer(theme, "lyrics", &json!({"format": {"size": "big"}})),
            Err(EditError::Shape(_))
        ));
        assert!(matches!(
            change_layer(theme, "lyrics", &json!([1])),
            Err(EditError::Shape(_))
        ));
    }

    #[test]
    fn theme_changes() {
        let mut item = evening();
        let theme = content_mut(&mut item).unwrap();
        change_theme(
            theme,
            &json!({"format": {"caps": "all"}, "transition": {"type": "slide", "duration": 0.4}}),
        )
        .unwrap();
        assert_eq!(
            theme.format.as_ref().unwrap().caps,
            Some(crate::text::Caps::All)
        );
        // The rest of the theme's format is kept.
        assert!(theme.format.as_ref().unwrap().shadow.is_some());
        assert_eq!(
            theme.transition.as_ref().unwrap().transition_type,
            super::super::TransitionType::Slide
        );
        // A Bible theme, and back.
        change_theme(theme, &json!({"for": "bible"})).unwrap();
        assert_eq!(theme.use_for, super::super::ThemeUse::Bible);
        change_theme(theme, &json!({"for": null})).unwrap();
        assert_eq!(theme.use_for, super::super::ThemeUse::All);
        assert_eq!(
            change_theme(theme, &json!({"layers": []})),
            Err(EditError::Property("layers".into()))
        );
        assert_eq!(
            change_theme(theme, &json!({"background": "blue"})),
            Err(EditError::Colour("blue".into()))
        );
    }

    #[test]
    fn backgrounds_change_kind_and_keep_the_layer() {
        let mut item = evening();
        // Evening's glow is a radial gradient over the whole canvas.
        assert_eq!(background(content(&item)).kind, BackgroundKind::Gradient);

        let asset = AssetRef::blake3(&"ab".repeat(32));
        let mut picture = Background::new(BackgroundKind::Picture);
        picture.asset = Some(asset.clone());
        picture.fit = Some(MediaFit::Cover);
        set_background(&mut item, picture).unwrap();
        let now = background(content(&item));
        assert_eq!(now.kind, BackgroundKind::Picture);
        assert_eq!(now.asset.as_ref(), Some(&asset));
        assert_eq!(item.asset_refs(), vec![asset.clone()]);
        // The layer kept its id.
        assert_eq!(content(&item).layers[0].id.as_str(), "glow");

        // A video keeps the file when none is given.
        set_background(&mut item, Background::new(BackgroundKind::Video)).unwrap();
        assert_eq!(content(&item).layers[0].layer_type, LayerType::Video);
        assert!(errors(&item).is_empty(), "{:?}", errors(&item));

        // A colour removes the layer and the assets with it.
        let mut colour = Background::new(BackgroundKind::Colour);
        colour.colour = Some("#112233".into());
        set_background(&mut item, colour).unwrap();
        assert!(background_layer(content(&item)).is_none());
        // It is the palette's Background, which the theme names.
        assert_eq!(content(&item).background.as_deref(), Some("background"));
        let palette = content(&item).palette.clone().unwrap();
        assert_eq!(palette.background.as_deref(), Some("#112233"));
        assert_eq!(
            background(content(&item)).colour.as_deref(),
            Some("#112233")
        );
        assert_eq!(item.asset_refs(), Vec::<AssetRef>::new());

        // A gradient adds a layer at the bottom, starting from the colour.
        set_background(&mut item, Background::new(BackgroundKind::Gradient)).unwrap();
        let layer = &content(&item).layers[0];
        assert_eq!(layer.id.as_str(), "background");
        let Some(Paint::Gradient(gradient)) = &layer.props.fill else {
            panic!("no gradient");
        };
        assert_eq!(gradient.stops[0].color, "#112233");

        set_background(&mut item, Background::new(BackgroundKind::Transparent)).unwrap();
        assert_eq!(background(content(&item)).kind, BackgroundKind::Transparent);
        assert!(errors(&item).is_empty(), "{:?}", errors(&item));
    }

    #[test]
    fn a_video_background_plays_a_part_of_its_clip() {
        let mut item = evening();
        let asset = AssetRef::blake3(&"cd".repeat(32));
        let mut video = Background::new(BackgroundKind::Video);
        video.asset = Some(asset.clone());
        set_background(&mut item, video.clone()).unwrap();
        // The whole clip by default: nothing written.
        let now = background(content(&item));
        assert_eq!((now.start, now.end), (None, None));
        let written = serde_json::to_value(&content(&item).layers[0]).unwrap();
        assert!(written.get("start").is_none() && written.get("end").is_none());

        // Set, read and written in seconds.
        video.start = Some(2.5);
        video.end = Some(7.0);
        set_background(&mut item, video).unwrap();
        let now = background(content(&item));
        assert_eq!((now.start, now.end), (Some(2.5), Some(7.0)));
        let written = serde_json::to_value(&content(&item).layers[0]).unwrap();
        assert_eq!(written["start"], json!(2.5));
        assert_eq!(written["end"], json!(7.0));
        assert!(errors(&item).is_empty(), "{:?}", errors(&item));
        // Another change to the same video keeps the part.
        let mut fit = Background::new(BackgroundKind::Video);
        fit.fit = Some(MediaFit::Contain);
        set_background(&mut item, fit).unwrap();
        assert_eq!(background(content(&item)).start, Some(2.5));

        // An item's change sets the part on its own.
        let mut theme = content(&item).clone();
        let change: BackgroundChange =
            serde_json::from_value(json!({"start": 1, "end": 4})).unwrap();
        apply_background_change(&mut theme, &change);
        let now = background(&theme);
        assert_eq!((now.start, now.end), (Some(1.0), Some(4.0)));
        // A picture has none.
        let mut picture = Background::new(BackgroundKind::Picture);
        picture.asset = Some(asset);
        set_background(&mut item, picture).unwrap();
        let now = background(content(&item));
        assert_eq!((now.start, now.end), (None, None));
    }

    #[test]
    fn a_chosen_file_keeps_its_name() {
        let mut item = evening();
        let asset = AssetRef::blake3(&"cd".repeat(32));
        let mut video = Background::new(BackgroundKind::Video);
        video.asset = Some(asset.clone());
        video.asset_name = Some("Sunrise loop".into());
        set_background(&mut item, video).unwrap();
        let written = serde_json::to_value(&content(&item).layers[0]).unwrap();
        assert_eq!(written["assetName"], json!("Sunrise loop"));
        // Kept with the same file; gone with a gradient.
        let mut fit = Background::new(BackgroundKind::Video);
        fit.fit = Some(MediaFit::Contain);
        set_background(&mut item, fit).unwrap();
        assert_eq!(
            background(content(&item)).asset_name.as_deref(),
            Some("Sunrise loop")
        );
        // An item's change names its own file.
        let mut theme = content(&item).clone();
        let change: BackgroundChange = serde_json::from_value(json!({
            "kind": "video", "asset": format!("blake3:{}", "ab".repeat(32)), "assetName": "Rain"
        }))
        .unwrap();
        assert_eq!(
            serde_json::to_value(&change).unwrap()["assetName"],
            json!("Rain")
        );
        apply_background_change(&mut theme, &change);
        assert_eq!(background(&theme).asset_name.as_deref(), Some("Rain"));
        set_background(&mut item, Background::new(BackgroundKind::Gradient)).unwrap();
        assert_eq!(background(content(&item)).asset_name, None);
    }

    #[test]
    fn a_picture_needs_a_file() {
        let mut item = evening();
        assert_eq!(
            set_background(&mut item, Background::new(BackgroundKind::Picture)),
            Err(EditError::Needs("a file"))
        );
        let mut colour = Background::new(BackgroundKind::Colour);
        colour.colour = Some("teal".into());
        assert_eq!(
            set_background(&mut item, colour),
            Err(EditError::Colour("teal".into()))
        );
    }
}
