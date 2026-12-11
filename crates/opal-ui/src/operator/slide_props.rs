//! The properties of the slide itself in the song and slides editor: its
//! text box, typography, background, effects, layout and footer, for the
//! slide the words' cursor is in, its section or every slide.
//!
//! The controls are the theme editor's own (`TypographyControls`,
//! `BackgroundControls`, `Row`, the shared fields); here they change the
//! item's changes to its theme rather than the theme. A finished change
//! runs `editor.change_slide`, which the core passes back to the editor
//! (`Event::EditorRequested`) to make in the draft; a slider being dragged
//! only redraws the slide beside the words. Undo and Redo step back
//! through these changes while no text field has the keyboard.

use std::collections::BTreeMap;

use opal_api::{ChangeSlide, EditorRequest, ResetGroup, ResetSlide, SlideGroup, SlideScope};
use opal_model::theme::edit::{self, Background, BackgroundKind};
use opal_model::theme::item_edit::{self, Scope};
use opal_model::theme::layout::LayerContent;
use opal_model::theme::placement::{self, Grab, Keys, Placed, Targets};
use opal_model::theme::{
    Anchor, BackgroundChange, Canvas, Focus, GradientType, Placeholder, Rect, ResolvedLayer, Size,
    Target, Theme, ThemeContent, ThemeOverrides, lay_out,
};
use opal_model::{AssetRef, Item, SectionId};
use serde_json::{Map, Value, json};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::Operator;
use super::editor::Shown;
use super::media_picker::Purpose;
use super::theme_editor::{FITS, add_stop, colour, opaque_hex, picked};
use crate::editing::theme::{self, Number, TextLook};
use crate::{ChangeMarks, SlideBox, SlideEffects, SlideLabels, SlideModel, ThemeStop};

/// The canvas the properties are measured on: points are measured on a
/// screen 1080 pixels high.
const CANVAS: (f64, f64) = (1920.0, 1080.0);

/// The background kinds offered, in order, after "Theme".
const KINDS: [BackgroundKind; 5] = [
    BackgroundKind::Colour,
    BackgroundKind::Gradient,
    BackgroundKind::Picture,
    BackgroundKind::Video,
    BackgroundKind::Feed,
];

/// The effects offered, by key, with the value that leaves the background
/// as it is.
const EFFECTS: [(&str, f64); 6] = [
    ("blur", 0.0),
    ("brightness", 100.0),
    ("contrast", 100.0),
    ("saturation", 100.0),
    ("greyscale", 0.0),
    ("noise", 0.0),
];

/// The groups of the slide's settings, and the keys of the values in each.
const GROUPS: [(&str, &[&str]); 9] = [
    (
        "text-box",
        &[
            "anchor", "width", "height", "margin-x", "margin-y", "rotation", "opacity",
        ],
    ),
    (
        "typography",
        &[
            "font",
            "weight",
            "size",
            "colour",
            "caps",
            "lines",
            "position",
            "align",
            "valign",
            "line-height",
            "letter-spacing",
            "outline",
            "outline-width",
            "outline-colour",
            "shadow",
            "shadow-colour",
            "shadow-x",
            "shadow-y",
            "shadow-blur",
        ],
    ),
    ("outline", &["outline", "outline-width", "outline-colour"]),
    (
        "shadow",
        &[
            "shadow",
            "shadow-colour",
            "shadow-x",
            "shadow-y",
            "shadow-blur",
        ],
    ),
    (
        "background",
        &[
            "background",
            "background-colour",
            "background-fit",
            "background-focus",
            "background-part",
        ],
    ),
    (
        "effects",
        &[
            "blur",
            "brightness",
            "contrast",
            "saturation",
            "greyscale",
            "noise",
        ],
    ),
    ("footer", &["footer"]),
    ("slide", &["layout"]),
    ("transition", &["transition"]),
];

/// The slide properties' own state, beside the draft.
#[derive(Default)]
pub(super) struct SlideView {
    /// What a change is for: 0 the slide, 1 its section, 2 every slide.
    scope: usize,
    /// The slide the words' cursor is in: its section and index.
    pub(super) current: Option<(SectionId, usize)>,
    /// The text layer that shows the slide's words.
    words: Option<String>,
    /// How the words look on this slide, for changes that need the rest of
    /// an outline or shadow.
    look: Option<TextLook>,
    /// The fonts offered, as shown.
    fonts: Vec<String>,
    /// The words' box resolved, and the area it is placed in, in canvas
    /// pixels, and whether its anchor across is `stretch`.
    stretched: bool,
    /// The background as it shows on this slide.
    background: Option<Background>,
    /// The background's effects as they show on this slide.
    filters: Vec<Value>,
    /// The Theme's layouts (masters), by id, as offered.
    masters: Vec<String>,
    /// Names of pictures and videos chosen in this session, by asset.
    names: BTreeMap<String, String>,
    /// A custom slide's text boxes, bottom first: each one's layer and
    /// where it is (fractions of the slide), as the slide beside the words
    /// shows them.
    boxes: Vec<(String, Placed)>,
    /// The layer of the box chosen on the slide.
    chosen: Option<String>,
    /// While a box is dragged: its layer, where it was when the pointer
    /// went down, and the slide's size on screen.
    dragged: Option<(String, Placed, (f32, f32))>,
    /// The safe area the boxes snap to.
    safe: Option<Placed>,
}

impl SlideView {
    /// What a change is for, as the API names it.
    pub(super) const fn api_scope(&self) -> SlideScope {
        match self.scope {
            0 => SlideScope::Slide,
            1 => SlideScope::Section,
            _ => SlideScope::Item,
        }
    }

    fn scope(&self) -> Option<Scope> {
        let (section, index) = self.current.clone()?;
        Some(match self.scope {
            0 => Scope::Slide { section, index },
            1 => Scope::Section(section),
            _ => Scope::Item,
        })
    }
}

const fn api_scope(scope: &Scope) -> SlideScope {
    match scope {
        Scope::Item => SlideScope::Item,
        Scope::Section(_) => SlideScope::Section,
        Scope::Slide { .. } => SlideScope::Slide,
    }
}

/// The value at `path` under `value`, if there is one.
fn at<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter()
        .try_fold(value, |v, key| v.get(key))
        .filter(|v| !v.is_null())
}

/// The keys of every value `level` (one level of an item's changes, as
/// JSON) changes, for the words' layer `words`.
fn level_keys(level: &Value, words: &str) -> Vec<&'static str> {
    let w = |path: &[&str]| {
        let mut full = vec!["layers", words];
        full.extend_from_slice(path);
        at(level, &full).is_some()
    };
    let b = |path: &[&str]| {
        let mut full = vec!["background"];
        full.extend_from_slice(path);
        at(level, &full).is_some()
    };
    let filter = |kind: &str| {
        at(level, &["background", "filters"])
            .and_then(Value::as_array)
            .is_some_and(|list| list.iter().any(|f| f["type"] == kind))
    };
    let checks: [(&str, bool); 37] = [
        (
            "anchor",
            w(&["frame", "x", "anchor"]) || w(&["frame", "y", "anchor"]),
        ),
        ("width", w(&["frame", "x", "size"])),
        ("height", w(&["frame", "y", "size"])),
        ("margin-x", w(&["frame", "x", "start"])),
        ("margin-y", w(&["frame", "y", "start"])),
        ("rotation", w(&["rotation"])),
        ("opacity", w(&["opacity"])),
        ("font", w(&["format", "font"])),
        (
            "weight",
            w(&["format", "weight"]) || w(&["format", "italic"]),
        ),
        ("size", w(&["format", "size"])),
        ("colour", w(&["format", "color"])),
        ("caps", w(&["format", "caps"])),
        (
            "lines",
            w(&["format", "underline"]) || w(&["format", "strikethrough"]),
        ),
        ("position", w(&["format", "position"])),
        ("align", w(&["format", "align"])),
        ("valign", w(&["format", "verticalAlign"])),
        ("line-height", w(&["format", "lineHeight"])),
        ("letter-spacing", w(&["format", "letterSpacing"])),
        ("outline", w(&["format", "outline"])),
        ("outline-width", w(&["format", "outline", "width"])),
        ("outline-colour", w(&["format", "outline", "color"])),
        ("shadow", w(&["format", "shadow"])),
        ("shadow-colour", w(&["format", "shadow", "color"])),
        ("shadow-x", w(&["format", "shadow", "x"])),
        ("shadow-y", w(&["format", "shadow", "y"])),
        ("shadow-blur", w(&["format", "shadow", "blur"])),
        (
            "background",
            b(&["kind"]) || b(&["gradient"]) || b(&["asset"]),
        ),
        ("background-colour", b(&["color"])),
        ("background-fit", b(&["fit"])),
        ("background-focus", b(&["focus"])),
        ("background-part", b(&["start"]) || b(&["end"])),
        ("blur", filter("blur")),
        ("brightness", filter("brightness")),
        ("contrast", filter("contrast")),
        ("saturation", filter("saturation")),
        ("greyscale", filter("greyscale")),
        ("noise", filter("noise")),
    ];
    let mut keys: Vec<&'static str> = checks
        .into_iter()
        .filter_map(|(key, set)| set.then_some(key))
        .collect();
    if at(level, &["footer"]).is_some() {
        keys.push("footer");
    }
    if at(level, &["master"]).is_some() {
        keys.push("layout");
    }
    if at(level, &["transition"]).is_some() {
        keys.push("transition");
    }
    keys
}

/// What resetting `key` writes at a level: null where it is set, so the
/// level follows the one below (and the levels under it too).
fn reset_change(key: &str, words: &str, own_filters: Option<&Vec<Value>>) -> Option<Value> {
    let layer = |change: Value| Some(json!({"layers": {words: change}}));
    let format = |name: &str| layer(json!({"format": {name: null}}));
    let outline = |name: &str| layer(json!({"format": {"outline": {name: null}}}));
    let shadow = |name: &str| layer(json!({"format": {"shadow": {name: null}}}));
    match key {
        "anchor" => layer(json!({"frame": {"x": {"anchor": null}, "y": {"anchor": null}}})),
        "width" => layer(json!({"frame": {"x": {"size": null, "min": null, "max": null}}})),
        "height" => layer(json!({"frame": {"y": {"size": null, "min": null, "max": null}}})),
        "margin-x" => layer(json!({"frame": {"x": {"start": null, "end": null}}})),
        "margin-y" => layer(json!({"frame": {"y": {"start": null, "end": null}}})),
        "rotation" => layer(json!({"rotation": null})),
        "opacity" => layer(json!({"opacity": null})),
        "font" => format("font"),
        "weight" => layer(json!({"format": {"weight": null, "italic": null}})),
        "size" => format("size"),
        "colour" => format("color"),
        "caps" => format("caps"),
        "lines" => layer(json!({"format": {"underline": null, "strikethrough": null}})),
        "position" => format("position"),
        "align" => format("align"),
        "valign" => format("verticalAlign"),
        "line-height" => format("lineHeight"),
        "letter-spacing" => format("letterSpacing"),
        "outline" => format("outline"),
        "outline-width" => outline("width"),
        "outline-colour" => outline("color"),
        "shadow" => format("shadow"),
        "shadow-colour" => shadow("color"),
        "shadow-x" => shadow("x"),
        "shadow-y" => shadow("y"),
        "shadow-blur" => shadow("blur"),
        "background" => Some(json!({"background": {
            "kind": null, "color": null, "gradient": null, "asset": null, "fit": null, "focus": null,
            "start": null, "end": null
        }})),
        "background-colour" => Some(json!({"background": {"color": null}})),
        "background-fit" => Some(json!({"background": {"fit": null}})),
        "background-focus" => Some(json!({"background": {"focus": null}})),
        "background-part" => Some(json!({"background": {"start": null, "end": null}})),
        "footer" => Some(json!({"footer": null})),
        "layout" => Some(json!({"master": null})),
        "transition" => Some(json!({"transition": null})),
        effect if EFFECTS.iter().any(|(k, _)| *k == effect) => {
            let rest: Vec<Value> = own_filters
                .into_iter()
                .flatten()
                .filter(|f| f["type"] != effect)
                .cloned()
                .collect();
            Some(
                json!({"background": {"filters": if rest.is_empty() { Value::Null } else { Value::Array(rest) }}}),
            )
        }
        _ => None,
    }
}

/// What restoring `group` writes at a level (as JSON): the reset of every
/// value in the group that the level changes, as each value's own reset
/// button writes it. `None` when the level changes nothing in the group.
fn group_reset(group: SlideGroup, level: &Value, words: &str) -> Option<Value> {
    let (_, keys) = GROUPS.iter().find(|(name, _)| *name == group.name())?;
    let set = level_keys(level, words);
    let mut out = json!({});
    let mut any = false;
    for key in keys.iter().filter(|key| set.contains(key)) {
        // The effects share one list, rebuilt below.
        if EFFECTS.iter().any(|(effect, _)| effect == key) {
            continue;
        }
        if let Some(change) = reset_change(key, words, None) {
            merge_reset(&mut out, &change);
            any = true;
        }
    }
    if group == SlideGroup::Effects && set.iter().any(|k| EFFECTS.iter().any(|(e, _)| e == k)) {
        let rest: Vec<Value> = at(level, &["background", "filters"])
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|f| !EFFECTS.iter().any(|(effect, _)| f["type"] == *effect))
            .cloned()
            .collect();
        let filters = if rest.is_empty() {
            Value::Null
        } else {
            Value::Array(rest)
        };
        merge_reset(&mut out, &json!({"background": {"filters": filters}}));
        any = true;
    }
    any.then_some(out)
}

/// Merges the reset `from` into `into`: groups member by member, and a
/// null (which removes a whole group) wins over changes inside it.
fn merge_reset(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(into), Value::Object(from)) => {
            for (key, value) in from {
                match into.get_mut(key) {
                    Some(Value::Null) => {}
                    Some(existing) if existing.is_object() && value.is_object() => {
                        merge_reset(existing, value);
                    }
                    _ => {
                        into.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (into, from) => *into = from.clone(),
    }
}

/// `keys` as the marks write them: ",a,b,".
fn key_list<'a>(keys: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::from(",");
    for key in keys {
        out.push_str(key);
        out.push(',');
    }
    out
}

/// Each level of `overrides` as JSON: the item's (without its sections),
/// a section's (without its slides) and a slide's.
fn levels(overrides: &ThemeOverrides, section: &SectionId, index: usize) -> [Value; 3] {
    let all = serde_json::to_value(overrides).unwrap_or(Value::Null);
    let mut item = all.clone();
    if let Some(map) = item.as_object_mut() {
        map.remove("sections");
    }
    let mut section_level = all["sections"][section.as_str()].clone();
    if let Some(map) = section_level.as_object_mut() {
        map.remove("slides");
    }
    let slide = all["sections"][section.as_str()]["slides"][index.to_string()].clone();
    [slide, section_level, item]
}

/// The anchor as the grid shows it: 0, 0.5 or 1.
fn anchor_place(anchor: Option<&Anchor>) -> f32 {
    match anchor {
        Some(Anchor::Start) => 0.0,
        Some(Anchor::End) => 1.0,
        _ => 0.5,
    }
}

fn anchor_name(place: f32) -> &'static str {
    if place < 0.25 {
        "start"
    } else if place > 0.75 {
        "end"
    } else {
        "centre"
    }
}

/// `filters` with effect `key` set to `value` (a percentage), or taken
/// off at its neutral value; the effects keep the order they are offered
/// in, after any others.
pub(super) fn effects_with(mut filters: Vec<Value>, key: &str, value: f64) -> Vec<Value> {
    let Some(neutral) = EFFECTS.iter().find(|(k, _)| *k == key).map(|(_, n)| *n) else {
        return filters;
    };
    filters.retain(|f| f["type"] != key);
    if (value - neutral).abs() > 1e-6 {
        let filter = if key == "blur" {
            json!({"type": "blur", "radius": theme::round(value / 100.0, 4)})
        } else {
            json!({"type": key, "amount": theme::round(value / 100.0, 3)})
        };
        let order = |f: &Value| {
            EFFECTS
                .iter()
                .position(|(k, _)| f["type"] == *k)
                .unwrap_or(99)
        };
        filters.push(filter);
        filters.sort_by_key(order);
    }
    filters
}

pub(super) fn effect_value(filters: &[Value], key: &str, neutral: f64) -> f64 {
    let Some(filter) = filters.iter().find(|f| f["type"] == key) else {
        return neutral;
    };
    if key == "blur" {
        return filter["radius"].as_f64().unwrap_or(0.01) * 100.0;
    }
    filter["amount"].as_f64().unwrap_or(1.0) * 100.0
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "values shown in the controls"
)]
fn f(value: f64) -> f32 {
    value as f32
}

fn strings(list: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        list.into_iter().map(SharedString::from).collect::<Vec<_>>(),
    ))
}

impl Operator {
    fn slide_model(&self) -> SlideModel<'_> {
        self.editor_window.global::<SlideModel<'_>>()
    }

    /// Custom slides' own footer text was typed: it is the item's, and the
    /// slide shows it at once.
    fn footer_text_edited(&self, text: &str) {
        self.edit(Shown::Status, |draft| {
            draft.set_footer_text(text);
        });
        self.show_current_section();
    }

    /// Puts the slide properties' words in place, from Fluent.
    pub(super) fn set_slide_texts(&self) {
        let t = |id: &str| -> SharedString { self.text.text(&format!("slide-props-{id}")).into() };
        let restore = |group: &str| -> SharedString {
            self.text
                .text_with("editor-restore-group", &[("group", &t(group))])
                .into()
        };
        self.slide_model().set_labels(SlideLabels {
            apply_to: t("apply-to"),
            reset_scope: t("reset-scope"),
            restore: self.text.text("editor-restore").into(),
            restore_text_box: restore("text-box"),
            restore_typography: restore("typography"),
            restore_background: restore("background"),
            restore_effects: restore("effects"),
            restore_slide: restore("slide"),
            restore_footer: restore("footer-group"),
            footer_group: t("footer-group"),
            footer_text: t("footer-text"),
            text_box: t("text-box"),
            typography: t("typography"),
            background: t("background"),
            effects: t("effects"),
            slide: t("slide"),
            anchor: t("anchor"),
            width: t("width"),
            height: t("height"),
            margin_across: t("margin-across"),
            margin_down: t("margin-down"),
            rotation: t("rotation"),
            opacity: t("opacity"),
            blur: t("blur"),
            brightness: t("brightness"),
            contrast: t("contrast"),
            saturation: t("saturation"),
            greyscale: t("greyscale"),
            noise: t("noise"),
            effects_help: t("effects-help"),
            footer: t("footer"),
            layout: t("layout"),
            no_words: t("no-words"),
            boxes: t("boxes"),
            reset_place: t("reset-place"),
            reset_place_tip: t("reset-place-tip"),
        });
        let kinds = std::iter::once(self.text.text("slide-props-kind-theme")).chain(
            ["colour", "gradient", "picture", "video", "feed"]
                .iter()
                .map(|kind| self.text.text(&format!("theme-editor-kind-{kind}"))),
        );
        self.slide_model().set_kinds(strings(kinds));
    }

    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    pub(super) fn connect_slide_props(&self) {
        let model = self.slide_model();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        macro_rules! on {
            ($setter:ident, |$($arg:ident),*| $o:ident => $body:expr) => {{
                let with = with.clone();
                model.$setter(move |$($arg),*| {
                    opal_crash::guard(|| {
                        with(&|$o: &Operator| {
                            $body;
                        });
                    });
                });
            }};
        }
        on!(on_scope_chosen, |scope| o => {
            o.editor.borrow_mut().slide.scope = usize::try_from(scope).unwrap_or(0).min(2);
            o.show_slide_props();
        });
        on!(on_reset_scope, | | o => o.slide_reset_scope());
        on!(on_reset, |key| o => o.slide_reset(&key));
        on!(on_reset_group, |name| o => {
            if let Some(group) = SlideGroup::from_name(&name) {
                o.slide_reset_group(group);
            }
        });
        on!(on_anchor_chosen, |x, y| o => {
            o.slide_words(&json!({"frame": {
                "x": {"anchor": anchor_name(x)},
                "y": {"anchor": anchor_name(y)},
            }}), true);
        });
        on!(on_box_changed, |key, value, last| o => o.slide_box(&key, f64::from(value), last));
        on!(on_text_number, |key, value, last| o => {
            let look = o.editor.borrow().slide.look.clone();
            if let (Some(number), Some(look)) = (Number::from_key(&key), look) {
                o.slide_words(&theme::number_change(number, f64::from(value), &look), last);
            }
        });
        on!(on_text_flag, |key, on| o => {
            let look = o.editor.borrow().slide.look.clone();
            if let Some(change) = look.and_then(|look| theme::flag_change(&key, on, &look)) {
                o.slide_words(&change, true);
            }
        });
        on!(on_text_choice, |key, i| o => {
            let fonts = o.editor.borrow().slide.fonts.clone();
            let font = o.editor.borrow().slide.look.as_ref().map(|look| look.font.clone());
            let weights = font.map_or_else(Vec::new, |f| opal_render::fonts::family_weights(&f));
            let change = usize::try_from(i)
                .ok()
                .and_then(|i| theme::choice_change(&key, i, &fonts, &weights));
            if let Some(change) = change {
                o.slide_words(&change, true);
            }
        });
        on!(on_text_colour, |key, hex, alpha| o => {
            let look = o.editor.borrow().slide.look.clone();
            let change = picked(&hex, alpha)
                .zip(look)
                .and_then(|(hex, look)| theme::colour_change(&key, &hex, &look));
            if let Some(change) = change {
                o.slide_words(&change, true);
            }
        });
        on!(on_kind_chosen, |kind| o => o.slide_kind(kind));
        on!(on_bg_colour_picked, |hex, alpha| o => {
            if let Some(hex) = picked(&hex, alpha) {
                let code = o.slide_model().get_code();
                let mut change = json!({"color": hex});
                if code == "theme" {
                    change["kind"] = json!("colour");
                }
                o.slide_change(json!({"background": change}), true);
            }
        });
        on!(on_gradient_type_chosen, |kind| o => o.slide_gradient(true, |g| {
            if kind == 1 {
                g.gradient_type = GradientType::Radial;
                g.radius = g.radius.or(Some(1.0));
            } else {
                g.gradient_type = GradientType::Linear;
                g.angle = g.angle.or(Some(180.0));
            }
        }));
        on!(on_gradient_angle_changed, |angle, last| o => o.slide_gradient(last, |g| {
            g.angle = Some(theme::round(f64::from(angle), 1));
        }));
        on!(on_gradient_centre_set, |x, y| o => o.slide_gradient(true, |g| {
            g.centre = Some(Focus {
                x: Some(theme::round(f64::from(x), 3)),
                y: Some(theme::round(f64::from(y), 3)),
                extra: opal_model::Extra::new(),
            });
        }));
        on!(on_stop_colour_picked, |i, hex, alpha| o => {
            if let Some(hex) = picked(&hex, alpha) {
                o.slide_gradient(true, |g| {
                    if let Some(stop) = usize::try_from(i).ok().and_then(|i| g.stops.get_mut(i)) {
                        stop.color.clone_from(&hex);
                    }
                });
            }
        });
        on!(on_stop_moved, |i, at, last| o => o.slide_gradient(last, |g| {
            if let Some(stop) = usize::try_from(i).ok().and_then(|i| g.stops.get_mut(i)) {
                stop.at = theme::round(f64::from(at), 3);
            }
            if last {
                g.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
            }
        }));
        on!(on_add_stop, | | o => o.slide_gradient(true, add_stop));
        on!(on_remove_stop, |i| o => o.slide_gradient(true, |g| {
            if g.stops.len() > 2 && let Ok(i) = usize::try_from(i) && i < g.stops.len() {
                g.stops.remove(i);
            }
        }));
        on!(on_gradient_animated_toggled, |on| o => o.slide_gradient(true, |g| {
            super::theme_editor::toggle_gradient_animation(g, on);
        }));
        on!(on_gradient_motion_chosen, |motion| o => o.slide_gradient(true, |g| {
            super::theme_editor::set_gradient_motion(g, motion);
        }));
        on!(on_gradient_duration_changed, |seconds, last| o => o.slide_gradient(last, |g| {
            super::theme_editor::set_gradient_duration(g, seconds);
        }));
        on!(on_choose_media, | | o => {
            let code = o.slide_model().get_code();
            if code == "feed" {
                o.slide_choose_feed();
            } else {
                o.slide_choose_media(code == "video");
            }
        });
        on!(on_fit_chosen, |fit| o => {
            if let Some(fit) = usize::try_from(fit).ok().and_then(|i| FITS.get(i)) {
                o.slide_change(json!({"background": {"fit": fit.as_str()}}), true);
            }
        });
        on!(on_video_time_edited, |key, text| o => o.slide_video_part(&key, &text));
        on!(on_focus_set, |x, y| o => {
            o.slide_change(json!({"background": {"focus": {
                "x": theme::round(f64::from(x), 3),
                "y": theme::round(f64::from(y), 3),
            }}}), true);
        });
        on!(on_effect_changed, |key, value, last| o => o.slide_effect(&key, f64::from(value), last));
        on!(on_footer_toggled, |on| o => o.slide_change(json!({"footer": on}), true));
        on!(on_footer_text_edited, |text| o => o.footer_text_edited(&text));
        model.on_place_grab_at(|b, x, y, w, h| super::boxes::grab_at(&b, (x, y), (w, h)));
        {
            let with = with.clone();
            model.on_place_press(move |x, y, w, h| {
                let grab = std::cell::Cell::new(-1);
                opal_crash::guard(|| {
                    with(&|o: &Operator| grab.set(o.place_press((x, y), (w, h))));
                });
                grab.get()
            });
        }
        {
            let with = with.clone();
            model.on_place_next(move |forward| {
                let taken = std::cell::Cell::new(false);
                opal_crash::guard(|| {
                    with(&|o: &Operator| taken.set(o.place_next(forward)));
                });
                taken.get()
            });
        }
        on!(on_place_drag, |grab, dx, dy, shift, alt, command, last| o => {
            o.place_drag(
                grab,
                (f64::from(dx), f64::from(dy)),
                super::boxes::keys(shift, alt, command),
                last,
            );
        });
        on!(on_place_nudge, |dx, dy| o => o.place_nudge(f64::from(dx), f64::from(dy)));
        on!(on_place_typed, |field, value| o => o.place_typed(field, f64::from(value)));
        on!(on_place_reset, | | o => {
            let chosen = o.editor.borrow().slide.chosen.clone();
            if let Some(id) = chosen {
                o.place_keep(&id, &Placed::reset());
            }
        });
        on!(on_layout_chosen, |i| o => {
            let master = usize::try_from(i)
                .ok()
                .and_then(|i| o.editor.borrow().slide.masters.get(i).cloned());
            if let Some(master) = master {
                o.slide_change(json!({"master": master}), true);
            }
        });
    }

    /// The Theme the item is shown with, or Opal's built-in one.
    fn slide_theme(&self) -> ThemeContent {
        let view = self.editor.borrow();
        view.theme
            .as_ref()
            .and_then(|(item, _)| item.body.theme().cloned())
            .unwrap_or_else(ThemeContent::basic)
    }

    /// Shows the properties of the slide the cursor is in, at the chosen
    /// scope.
    #[allow(clippy::too_many_lines, reason = "fills the groups, one value a line")]
    pub(super) fn show_slide_props(&self) {
        let model = self.slide_model();
        let content = self.slide_theme();
        let (item, current, scope_index, kind_ok) = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else {
                model.set_available(false);
                return;
            };
            let kind_ok = matches!(
                draft.item().kind(),
                opal_model::Kind::Song | opal_model::Kind::Slides
            );
            (
                draft.item().clone(),
                view.slide.current.clone(),
                view.slide.scope,
                kind_ok,
            )
        };
        let Some((section, index)) = current.filter(|_| kind_ok) else {
            model.set_available(false);
            model.set_can_reset(false);
            return;
        };
        model.set_available(true);
        model.set_scope(i32::try_from(scope_index).unwrap_or(0));

        // The scopes: this slide, the section by its heading, every slide.
        let heading = {
            let view = self.editor.borrow();
            item.body
                .lyrics()
                .and_then(|l| l.sections.iter().find(|s| s.id == section))
                .map_or_else(String::new, |s| {
                    crate::editing::draft::Draft::heading(s, &view.names)
                })
        };
        let every = if item.kind() == opal_model::Kind::Song {
            "slide-props-scope-song"
        } else {
            "slide-props-scope-slides"
        };
        model.set_scopes(strings([
            self.text.text("slide-props-scope-slide"),
            heading,
            self.text.text(every),
        ]));

        // The slide as it is laid out.
        let canvas = Canvas::new(CANVAS.0, CANVAS.1);
        let resolved = lay_out(
            Theme {
                content: &content,
                id: None,
                title: "",
                source: opal_model::theme::ThemeSource::Item,
            },
            &Target::item(&item).slide(&section, index),
            &canvas,
        );
        let words: Option<&ResolvedLayer> = resolved.placeholder(&Placeholder::Lyrics);
        model.set_has_words(words.is_some());
        let words_id = words.map(|l| l.id.as_str().to_owned());
        self.show_slide_boxes(&content, &item, (&section, index), words_id.as_deref());

        // The text box.
        let mut stretched = false;
        if let Some(layer) = words {
            let frame = layer.props.frame.clone().unwrap_or_default();
            let safe = frame.area.as_ref() == Some(&opal_model::theme::Area::Safe);
            let area = if safe {
                resolved.safe
            } else {
                Rect::of_size(resolved.canvas)
            };
            let size = Size::new(CANVAS.0, CANVAS.1);
            let margin = |axis: Option<&opal_model::theme::Axis>, basis: f64| {
                axis.and_then(|a| a.start.as_ref())
                    .map_or(0.0, |l| l.resolve(basis, size) / basis * 100.0)
            };
            stretched = frame.x.as_ref().and_then(|a| a.anchor.as_ref()) == Some(&Anchor::Stretch);
            model.set_box(SlideBox {
                anchor_x: anchor_place(frame.x.as_ref().and_then(|a| a.anchor.as_ref())),
                anchor_y: anchor_place(frame.y.as_ref().and_then(|a| a.anchor.as_ref())),
                width: f((layer.rect.width / area.width * 100.0).round()),
                height: f((layer.rect.height / area.height * 100.0).round()),
                margin_x: f(margin(frame.x.as_ref(), area.width).round()),
                margin_y: f(margin(frame.y.as_ref(), area.height).round()),
                rotation: f(layer.rotation.round()),
                opacity: f((layer.opacity * 100.0).round()),
            });
            let look = theme::text_look(layer, resolved.canvas);
            let (text, fonts) = self.text_model(&content, &look);
            model.set_text(text);
            model.set_fonts(strings(fonts.iter().cloned()));
            let mut view = self.editor.borrow_mut();
            view.slide.look = Some(look);
            view.slide.fonts = fonts;
        }

        // The background as this slide shows it.
        let overrides = item
            .theme
            .as_ref()
            .map_or_else(ThemeOverrides::default, |t| t.overrides.clone());
        let mut merged: Option<BackgroundChange> = None;
        let chain = [
            overrides.background.as_ref(),
            overrides
                .sections
                .get(&section)
                .and_then(|s| s.background.as_ref()),
            overrides
                .slide(&section, index)
                .and_then(|s| s.background.as_ref()),
        ];
        for change in chain.into_iter().flatten() {
            merged
                .get_or_insert_with(BackgroundChange::default)
                .merge(change);
        }
        let mut shown_content = content.clone();
        if let Some(change) = &merged {
            edit::apply_background_change(&mut shown_content, change);
        }
        let background = edit::background(&shown_content);
        let code = match merged.as_ref().and_then(|m| m.kind.as_ref()) {
            Some(kind) if kind.is_known() => kind.as_str().to_owned(),
            _ => "theme".to_owned(),
        };
        model.set_kind(if code == "theme" {
            0
        } else {
            KINDS
                .iter()
                .position(|k| k.as_str() == code)
                .map_or(0, |i| i32::try_from(i + 1).unwrap_or(0))
        });
        model.set_code(code.as_str().into());
        let canvas_colour = background
            .colour
            .clone()
            .unwrap_or_else(|| "#000000".to_owned());
        model.set_bg_colour(colour(&canvas_colour));
        model.set_bg_hex(opaque_hex(&canvas_colour).into());
        model.set_bg_alpha(f(theme::alpha_of(&canvas_colour)));
        let gradient = background.gradient.clone();
        model.set_gradient_type(i32::from(
            gradient
                .as_ref()
                .is_some_and(|g| g.gradient_type == GradientType::Radial),
        ));
        model.set_gradient_angle(f(gradient.as_ref().and_then(|g| g.angle).unwrap_or(180.0)));
        let centre = gradient.as_ref().and_then(|g| g.centre.as_ref());
        model.set_gradient_centre_x(f(centre.and_then(|c| c.x).unwrap_or(0.5)));
        model.set_gradient_centre_y(f(centre.and_then(|c| c.y).unwrap_or(0.5)));
        model.set_stops(ModelRc::new(VecModel::from(
            gradient
                .as_ref()
                .map_or_else(Vec::new, |g| g.stops.clone())
                .iter()
                .map(|stop| ThemeStop {
                    colour: colour(&stop.color),
                    hex: opaque_hex(&stop.color).into(),
                    alpha: f(theme::alpha_of(&stop.color)),
                    at: f(stop.at),
                })
                .collect::<Vec<_>>(),
        )));
        let animation = gradient.as_ref().and_then(|g| g.animation.as_ref());
        model.set_gradient_animated(animation.is_some());
        model.set_gradient_motion(
            animation.map_or(0, |a| super::theme_editor::gradient_motion_index(&a.effect)),
        );
        model.set_gradient_duration(f(animation.map_or(
            opal_model::theme::DEFAULT_GRADIENT_DURATION,
            opal_model::theme::GradientAnimation::seconds,
        )));
        // The name it was chosen by, else the file's type.
        let title = background.asset.as_ref().and_then(|asset| {
            background.asset_name.clone().or_else(|| {
                self.editor
                    .borrow()
                    .slide
                    .names
                    .get(asset.as_str())
                    .cloned()
            })
        });
        let name = background.asset.as_ref().map_or_else(String::new, |asset| {
            title.as_deref().map_or_else(
                || {
                    let root = self
                        .library
                        .borrow()
                        .info()
                        .map(|info| std::path::PathBuf::from(info.root));
                    let kind = root
                        .and_then(|root| opal_render::FolderAssets::new(&root).path(asset))
                        .and_then(|path| {
                            path.extension().map(|e| e.to_string_lossy().to_uppercase())
                        })
                        .unwrap_or_default();
                    self.text
                        .text_with("theme-editor-media-file", &[("type", &kind)])
                },
                super::video_controls::shown_name,
            )
        });
        // A live feed is named by its camera, or its stream's address.
        let feed = background
            .device
            .clone()
            .or_else(|| background.url.clone())
            .filter(|_| background.kind == BackgroundKind::Feed);
        let name = feed.clone().unwrap_or(name);
        model.set_media_name(name.into());
        model.set_media_title(feed.or(title).unwrap_or_default().into());
        model.set_fit(
            background
                .fit
                .as_ref()
                .and_then(|fit| FITS.iter().position(|f| f == fit))
                .map_or(0, |i| i32::try_from(i).unwrap_or(0)),
        );
        let focus = background.focus.as_ref();
        model.set_focus_x(f(focus.and_then(|f| f.x).unwrap_or(0.5)));
        model.set_focus_y(f(focus.and_then(|f| f.y).unwrap_or(0.5)));
        let time = |t: Option<f64>| t.map_or_else(String::new, super::media_details::time_text);
        model.set_video_start(time(background.start).into());
        model.set_video_end(time(background.end).into());
        model.set_video_problem(slint::SharedString::new());

        // Effects: on the background layer, if there is one.
        let layer = edit::background_layer(&shown_content).map(|i| &shown_content.layers[i]);
        model.set_has_backdrop(layer.is_some());
        let filters: Vec<Value> =
            layer
                .and_then(|l| l.props.filters.as_ref())
                .map_or_else(Vec::new, |list| {
                    list.iter()
                        .filter_map(|f| serde_json::to_value(f).ok())
                        .collect()
                });
        model.set_effects(SlideEffects {
            blur: f(effect_value(&filters, "blur", 0.0)),
            brightness: f(effect_value(&filters, "brightness", 100.0)),
            contrast: f(effect_value(&filters, "contrast", 100.0)),
            saturation: f(effect_value(&filters, "saturation", 100.0)),
            greyscale: f(effect_value(&filters, "greyscale", 0.0)),
            noise: f(effect_value(&filters, "noise", 0.0)),
        });

        // The slide: its layout and footer.
        let masters: Vec<(String, String)> = content
            .masters
            .iter()
            .filter(|m| m.id.as_str() != opal_model::cover::MASTER)
            .map(|m| (m.id.as_str().to_owned(), m.name.clone()))
            .collect();
        let master = resolved.master.as_ref().map(|m| m.id.as_str().to_owned());
        if masters.is_empty() {
            // A Theme without layouts has the one: its own, by its name.
            let name = self
                .editor
                .borrow()
                .theme
                .as_ref()
                .map(|(theme, _)| theme.title.trim().to_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| self.text.text("slide-props-kind-theme"));
            model.set_layouts(strings([name]));
            model.set_layout(0);
        } else {
            model.set_layouts(strings(masters.iter().map(|(_, name)| name.clone())));
            model.set_layout(
                master
                    .and_then(|id| masters.iter().position(|(m, _)| *m == id))
                    .map_or(0, |i| i32::try_from(i).unwrap_or(0)),
            );
        }
        let footer = [
            overrides.slide(&section, index).and_then(|s| s.footer),
            overrides.sections.get(&section).and_then(|s| s.footer),
            overrides.footer,
        ]
        .into_iter()
        .flatten()
        .next()
        .unwrap_or(true);
        model.set_footer(footer);
        // Custom slides' own footer text, unless it is being typed.
        let own = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .map_or_else(String::new, |draft| {
                opal_model::theme::Footer::own_text(draft.item())
            });
        if model.get_footer_text().trim() != own.trim() {
            model.set_footer_text(own.into());
        }

        // What differs from the Theme, here and wider.
        let words_key = words_id.clone().unwrap_or_default();
        let [slide_level, section_level, item_level] = levels(&overrides, &section, index);
        let here = match scope_index {
            0 => &slide_level,
            1 => &section_level,
            _ => &item_level,
        };
        let here_keys = level_keys(here, &words_key);
        let section_keys = if scope_index == 0 {
            level_keys(&section_level, &words_key)
        } else {
            Vec::new()
        };
        let item_keys = if scope_index < 2 {
            level_keys(&item_level, &words_key)
        } else {
            Vec::new()
        };
        let heading_name = model.get_scopes().row_data(1).unwrap_or_default();
        model.set_marks(ChangeMarks {
            shown: true,
            here: key_list(here_keys.iter().copied()).into(),
            section: key_list(section_keys.iter().copied()).into(),
            item: key_list(item_keys.iter().copied()).into(),
            reset_text: self.text.text("slide-props-reset").into(),
            section_text: self
                .text
                .text_with(
                    "slide-props-changed-section",
                    &[("section", heading_name.as_str())],
                )
                .into(),
            item_text: self
                .text
                .text(if item.kind() == opal_model::Kind::Song {
                    "slide-props-changed-song"
                } else {
                    "slide-props-changed-slides"
                })
                .into(),
        });
        let changed_groups = GROUPS
            .iter()
            .filter(|(_, keys)| keys.iter().any(|k| here_keys.contains(k)))
            .map(|(name, _)| *name);
        model.set_changed_groups(key_list(changed_groups).into());

        // Every value that differs from the Theme on this slide, at any
        // scope, and the groups of them the ribbon marks.
        let mut all = level_keys(&slide_level, &words_key);
        all.extend(level_keys(&section_level, &words_key));
        all.extend(level_keys(&item_level, &words_key));
        all.sort_unstable();
        all.dedup();
        let mut marked: Vec<String> = all.iter().map(|k| (*k).to_owned()).collect();
        for (group, keys) in GROUPS {
            if keys.iter().any(|k| all.contains(k)) {
                marked.push(format!("g-{group}"));
            }
        }
        if all.iter().any(|k| k.starts_with("shadow")) {
            marked.push("g-shadow".to_owned());
        }
        // The Design tab's text buttons, each over its own flyout.
        let parts: [(&str, &[&str]); 3] = [
            (
                "g-type",
                &[
                    "font", "weight", "italic", "size", "colour", "caps", "lines", "position",
                ],
            ),
            (
                "g-paragraph",
                &["align", "valign", "line-height", "letter-spacing"],
            ),
            ("g-outline", &["outline", "outline-width", "outline-colour"]),
        ];
        for (mark, keys) in parts {
            if keys.iter().any(|k| all.contains(k)) {
                marked.push(mark.to_owned());
            }
        }
        if all.iter().any(|k| k.starts_with("margin")) {
            marked.push("g-margins".to_owned());
        }
        model.set_changed_keys(key_list(marked.iter().map(String::as_str)).into());

        // Under the slide: which it is, and its Theme.
        let theme_name = self
            .editor
            .borrow()
            .theme
            .as_ref()
            .map(|(theme, _)| theme.title.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.text.text("slide-props-kind-theme"));
        let number = (index + 1).to_string();
        let heading_text = heading_name.to_string();
        self.editor_model().set_slide_caption(
            self.text
                .text_with(
                    "ribbon-slide-caption",
                    &[
                        ("section", heading_text.as_str()),
                        ("slide", number.as_str()),
                        ("theme", theme_name.as_str()),
                    ],
                )
                .into(),
        );

        // A song's footer, as the slide shows it.
        if item.kind() == opal_model::Kind::Song {
            let template = theme::footer_layer(&content)
                .and_then(|id| content.layers.iter().find(|l| l.id == id))
                .and_then(|l| l.props.text.clone())
                .or_else(|| {
                    let footer = self.editor.borrow().theme_editor.footer.clone();
                    (!footer.is_empty()).then_some(footer)
                });
            let footer = opal_model::theme::Footer::of_item(&item, None);
            model.set_footer_preview(
                opal_render::theme::footer_text(&footer.text(template.as_deref())).into(),
            );
        }
        let scope = self.editor.borrow().slide.scope();
        model.set_can_reset(scope.is_some_and(|s| item_edit::has_changes(&overrides, &s)));

        let own_filters = at(here, &["background", "filters"])
            .and_then(Value::as_array)
            .cloned();
        let mut view = self.editor.borrow_mut();
        view.slide.words = words_id;
        view.slide.stretched = stretched;
        view.slide.background = Some(background);
        view.slide.filters = own_filters.unwrap_or(filters);
        view.slide.masters = masters.into_iter().map(|(id, _)| id).collect();
        drop(view);
        self.show_slide_transition();
    }

    /// A change to the words' text layer (as `theme.change_layer` writes
    /// one), for the chosen scope.
    fn slide_words(&self, change: &Value, last: bool) {
        let Some(words) = self.editor.borrow().slide.words.clone() else {
            return;
        };
        self.slide_change(json!({"layers": {words: change}}), last);
    }

    /// Makes `changes` (one level of an item's changes to its theme) for
    /// the chosen scope: while a slider moves (`last` false), only the
    /// slide beside the words shows it; then `editor.change_slide` makes
    /// it in the draft.
    pub(super) fn slide_change(&self, changes: Value, last: bool) {
        let (scope, current) = {
            let view = self.editor.borrow();
            (view.slide.scope(), view.slide.current.clone())
        };
        let (Some(scope), Some((section, index))) = (scope, current) else {
            return;
        };
        if !last {
            let item = self
                .editor
                .borrow()
                .draft
                .as_ref()
                .map(|d| d.item().clone());
            if let Some(mut item) = item
                && item_edit::change_overrides(&mut item, &scope, &changes).is_ok()
            {
                self.show_live_slide(&item, &section, index);
            }
            return;
        }
        self.dispatch(
            ChangeSlide {
                apply_to: api_scope(&scope),
                changes,
                section: Some(section.as_str().to_owned()),
                slide: Some(index),
            }
            .into(),
        );
    }

    /// Draws `item`'s slide beside the words (a change still being made).
    fn show_live_slide(&self, item: &Item, section: &SectionId, index: usize) {
        let Some(position) = item
            .body
            .lyrics()
            .and_then(|l| l.sections.iter().position(|s| &s.id == section))
        else {
            return;
        };
        self.play_item_video(item);
        let size = self.slide_picture_size();
        let picture = {
            let root = self
                .library
                .borrow()
                .info()
                .map(|info| std::path::PathBuf::from(info.root));
            let mut view = self.editor.borrow_mut();
            let view = &mut *view;
            let theme = view.theme.as_ref().map(|(item, source)| (item, *source));
            view.theme_editor.previewer.item_slide(
                item,
                theme,
                root.as_deref(),
                (position, index, 0),
                size,
            )
        };
        if let Some((picture, part)) = picture {
            let model = self.editor_model();
            model.set_slide_picture(picture);
            model.set_has_slide_picture(true);
            self.show_slide_part(part);
            self.follow_editor_video();
        }
        // The next drawing of the draft starts afresh.
        self.editor.borrow_mut().forget_picture();
    }

    /// A typed start or end of the background video, for the slides the
    /// group changes.
    fn slide_video_part(&self, key: &str, text: &str) {
        let shown = self
            .editor
            .borrow()
            .slide
            .background
            .as_ref()
            .map_or((None, None), |b| (b.start, b.end));
        match self.video_part_change(key, text, shown) {
            Ok(change) => self.slide_change(json!({ "background": change }), true),
            Err(problem) => self
                .editor_window
                .global::<SlideModel<'_>>()
                .set_video_problem(problem.into()),
        }
    }

    fn slide_box(&self, key: &str, value: f64, last: bool) {
        let stretched = self.editor.borrow().slide.stretched;
        let fraction = theme::round(value / 100.0, 3);
        let axis = |name: &str| if name == "width" { "x" } else { "y" };
        let change = match key {
            "width" | "height" => {
                let mut axis_change = json!({"size": fraction, "min": 0, "max": 1});
                if stretched && key == "width" {
                    axis_change["anchor"] = json!("centre");
                }
                json!({"frame": {axis(key): axis_change}})
            }
            "margin-x" => json!({"frame": {"x": {"start": fraction, "end": fraction}}}),
            "margin-y" => json!({"frame": {"y": {"start": fraction, "end": fraction}}}),
            "rotation" => json!({"rotation": theme::round(value, 0)}),
            "opacity" => json!({"opacity": fraction.clamp(0.0, 1.0)}),
            _ => return,
        };
        self.slide_words(&change, last);
    }

    fn slide_kind(&self, kind: i32) {
        match kind {
            0 => self.slide_reset("background"),
            1 => {
                let colour = self
                    .editor
                    .borrow()
                    .slide
                    .background
                    .as_ref()
                    .and_then(|b| b.colour.clone())
                    .unwrap_or_else(|| "#000000".to_owned());
                self.slide_change(
                    json!({"background": {"kind": "colour", "color": colour, "gradient": null, "asset": null}}),
                    true,
                );
            }
            2 => {
                let background = self.editor.borrow().slide.background.clone();
                let gradient = background
                    .as_ref()
                    .and_then(|b| b.gradient.clone())
                    .unwrap_or_else(|| {
                        edit::starting_gradient(
                            background
                                .as_ref()
                                .and_then(|b| b.colour.as_deref())
                                .unwrap_or("#24426B"),
                        )
                    });
                self.slide_change(
                    json!({"background": {"kind": "gradient", "gradient": gradient, "asset": null}}),
                    true,
                );
            }
            3 => self.slide_choose_media(false),
            4 => self.slide_choose_media(true),
            5 => self.slide_choose_feed(),
            _ => {}
        }
    }

    fn slide_gradient(&self, last: bool, f: impl FnOnce(&mut opal_model::theme::Gradient)) {
        let background = self.editor.borrow().slide.background.clone();
        let mut gradient = background
            .as_ref()
            .and_then(|b| b.gradient.clone())
            .unwrap_or_else(|| edit::starting_gradient("#24426B"));
        f(&mut gradient);
        self.slide_change(
            json!({"background": {"kind": "gradient", "gradient": gradient}}),
            last,
        );
    }

    fn slide_choose_media(&self, video: bool) {
        if self
            .editor
            .borrow()
            .draft
            .as_ref()
            .is_none_or(crate::editing::draft::Draft::is_read_only)
        {
            return;
        }
        self.open_media_picker(if video {
            Purpose::SlideVideo
        } else {
            Purpose::SlidePicture
        });
    }

    fn slide_choose_feed(&self) {
        if self
            .editor
            .borrow()
            .draft
            .as_ref()
            .is_none_or(crate::editing::draft::Draft::is_read_only)
        {
            return;
        }
        self.open_media_picker(Purpose::SlideFeed);
    }

    /// Makes the live feed chosen (a camera by name, `true`, or a stream's
    /// address) the background. Like a video, it plays behind every slide
    /// of the item, so it is always for the whole item.
    pub(super) fn slide_feed_chosen(&self, (camera, name): &(bool, String)) {
        self.editor.borrow_mut().slide.scope = 2;
        let fit = self
            .editor
            .borrow()
            .slide
            .background
            .as_ref()
            .and_then(|b| b.fit.clone())
            .unwrap_or(opal_model::theme::MediaFit::Cover);
        let (device, url) = if *camera {
            (json!(name), Value::Null)
        } else {
            (Value::Null, json!(name))
        };
        self.slide_change(
            json!({"background": {"kind": "feed", "device": device, "url": url, "asset": null, "assetName": null, "fit": fit.as_str(), "gradient": null}}),
            true,
        );
    }

    /// Makes the library's picture or video `asset` (named `title`) the
    /// background at the chosen scope. A video plays behind every slide of
    /// the item, so it is always for the whole item.
    pub(super) fn slide_media_chosen(&self, asset: &AssetRef, video: bool, title: &str) {
        {
            let mut view = self.editor.borrow_mut();
            view.slide
                .names
                .insert(asset.as_str().to_owned(), title.to_owned());
            if video {
                view.slide.scope = 2;
            }
        }
        let fit = self
            .editor
            .borrow()
            .slide
            .background
            .as_ref()
            .and_then(|b| b.fit.clone())
            .unwrap_or(opal_model::theme::MediaFit::Cover);
        let kind = if video { "video" } else { "picture" };
        self.slide_change(
            json!({"background": {"kind": kind, "asset": asset.as_str(), "assetName": title, "fit": fit.as_str(), "gradient": null}}),
            true,
        );
    }

    fn slide_effect(&self, key: &str, value: f64, last: bool) {
        let filters = self.editor.borrow().slide.filters.clone();
        if !EFFECTS.iter().any(|(k, _)| *k == key) {
            return;
        }
        let filters = effects_with(filters, key, value);
        self.slide_change(json!({"background": {"filters": filters}}), last);
    }

    fn slide_reset(&self, key: &str) {
        let (words, scope) = {
            let view = self.editor.borrow();
            (
                view.slide.words.clone().unwrap_or_default(),
                view.slide.scope,
            )
        };
        // An effect's reset rebuilds this level's own list without it.
        let own = {
            let view = self.editor.borrow();
            let item = view.draft.as_ref().map(|d| d.item().clone());
            let current = view.slide.current.clone();
            item.zip(current).and_then(|(item, (section, index))| {
                let overrides = item
                    .theme
                    .map_or_else(ThemeOverrides::default, |t| t.overrides);
                let levels = levels(&overrides, &section, index);
                at(&levels[scope.min(2)], &["background", "filters"])
                    .and_then(Value::as_array)
                    .cloned()
            })
        };
        if let Some(change) = reset_change(key, &words, own.as_ref()) {
            self.slide_change(change, true);
        }
    }

    fn slide_reset_scope(&self) {
        let (scope, current) = {
            let view = self.editor.borrow();
            (view.slide.scope(), view.slide.current.clone())
        };
        let (Some(scope), Some((section, index))) = (scope, current) else {
            return;
        };
        self.dispatch(
            ResetSlide {
                apply_to: api_scope(&scope),
                section: Some(section.as_str().to_owned()),
                slide: Some(index),
            }
            .into(),
        );
    }

    /// Restores `group` for the chosen scope (`editor.reset_group`).
    fn slide_reset_group(&self, group: SlideGroup) {
        let (scope, current) = {
            let view = self.editor.borrow();
            (view.slide.scope(), view.slide.current.clone())
        };
        let (Some(scope), Some((section, index))) = (scope, current) else {
            return;
        };
        self.dispatch(
            ResetGroup {
                apply_to: api_scope(&scope),
                group,
                section: Some(section.as_str().to_owned()),
                slide: Some(index),
            }
            .into(),
        );
    }

    /// Does what the core passed on: a change to how slides look, or
    /// taking changes away.
    pub(super) fn slide_request(&self, request: &EditorRequest) {
        let (apply_to, section, slide) = match request {
            EditorRequest::ChangeSlide {
                scope,
                section,
                slide,
                ..
            }
            | EditorRequest::ResetSlide {
                scope,
                section,
                slide,
            }
            | EditorRequest::ResetGroup {
                scope,
                section,
                slide,
                ..
            } => (*scope, section.clone(), *slide),
            _ => return,
        };
        let current = self.editor.borrow().slide.current.clone();
        let section = section
            .map(SectionId::from)
            .or_else(|| current.as_ref().map(|(s, _)| s.clone()));
        let index = slide
            .or_else(|| current.as_ref().map(|(_, i)| *i))
            .unwrap_or(0);
        let scope = match (apply_to, section) {
            (SlideScope::Item, _) => Scope::Item,
            (SlideScope::Section, Some(section)) => Scope::Section(section),
            (SlideScope::Slide, Some(section)) => Scope::Slide { section, index },
            _ => return,
        };
        let words = self.editor.borrow().slide.words.clone();
        let before = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            if draft.is_read_only() {
                return;
            }
            draft.item().clone()
        };
        // Changes to one value close together (a slider being dragged)
        // undo as one.
        let run = match request {
            // Each drag (or typed place) of a box is a step of its own.
            EditorRequest::ChangeSlide { changes, .. } if is_placement(changes) => String::new(),
            EditorRequest::ChangeSlide { changes, .. } => {
                format!("slide:{scope:?}:{}", shape(changes))
            }
            _ => String::new(),
        };
        let result = {
            let mut view = self.editor.borrow_mut();
            let Some(draft) = view.draft.as_mut() else {
                return;
            };
            match request {
                EditorRequest::ChangeSlide { changes, .. } => {
                    let changes = with_words(changes, words.as_deref());
                    draft.change_look(&scope, &changes)
                }
                EditorRequest::ResetGroup { group, .. } => {
                    // The group's changes at this scope, as each value's
                    // reset takes them away.
                    let overrides = draft
                        .item()
                        .theme
                        .as_ref()
                        .map_or_else(ThemeOverrides::default, |t| t.overrides.clone());
                    let level = match &scope {
                        Scope::Item => levels(&overrides, &SectionId::from(""), 0)[2].clone(),
                        Scope::Section(section) => levels(&overrides, section, 0)[1].clone(),
                        Scope::Slide { section, index } => {
                            levels(&overrides, section, *index)[0].clone()
                        }
                    };
                    group_reset(*group, &level, words.as_deref().unwrap_or_default())
                        .map_or(Ok(()), |changes| draft.change_look(&scope, &changes))
                }
                _ => {
                    draft.reset_look(&scope);
                    Ok(())
                }
            }
        };
        if let Err(error) = result {
            eprintln!("[opal-ui] a change to how slides look was refused: {error}");
            self.show_slide_props();
            return;
        }
        self.editor.borrow_mut().record(run, before);
        self.slide_changed();
    }

    /// Shows the draft again after a change to how slides look.
    fn slide_changed(&self) {
        self.editor.borrow_mut().forget_picture();
        self.show_editor(Shown::Status);
        self.show_current_section();
    }
}

impl Operator {
    /// A custom slide's text boxes, as the slide beside the words shows
    /// them (`section`'s slide `index` of `item` with `content`), with the
    /// chosen one (the words', at first).
    fn show_slide_boxes(
        &self,
        content: &ThemeContent,
        item: &Item,
        (section, index): (&SectionId, usize),
        words: Option<&str>,
    ) {
        let model = self.slide_model();
        let placeable = item.kind() == opal_model::Kind::Slides
            && !self
                .editor
                .borrow()
                .draft
                .as_ref()
                .is_none_or(crate::editing::draft::Draft::is_read_only);
        model.set_placeable(placeable);
        if !placeable {
            let mut view = self.editor.borrow_mut();
            view.slide.boxes.clear();
            view.slide.chosen = None;
            view.slide.dragged = None;
            drop(view);
            model.set_place_shown(false);
            return;
        }
        let (width, height) = self.slide_picture_size();
        let canvas = Canvas::new(f64::from(width), f64::from(height));
        let resolved = lay_out(
            Theme {
                content,
                id: None,
                title: "",
                source: opal_model::theme::ThemeSource::Item,
            },
            &Target::item(item).slide(section, index),
            &canvas,
        );
        let boxes: Vec<(String, Placed)> = resolved
            .visible()
            .filter(|layer| matches!(layer.content, LayerContent::Text(_)))
            .map(|layer| {
                (
                    layer.id.as_str().to_owned(),
                    Placed::of(layer.rect, canvas.size),
                )
            })
            .collect();
        let safe = Placed::of(
            opal_model::theme::SafeArea::ACTION.rect(canvas.size),
            canvas.size,
        );
        // Placed on this slide: the slide's own change has a frame.
        let overrides = item
            .theme
            .as_ref()
            .map_or_else(ThemeOverrides::default, |t| t.overrides.clone());
        let slide_level = levels(&overrides, section, index)[0].clone();
        {
            let mut view = self.editor.borrow_mut();
            let known = |id: &str| boxes.iter().any(|(b, _)| b == id);
            let keep = view.slide.chosen.clone().filter(|id| known(id));
            view.slide.chosen = keep
                .or_else(|| words.filter(|id| known(id)).map(str::to_owned))
                .or_else(|| boxes.first().map(|(id, _)| id.clone()));
            view.slide.boxes = boxes;
            view.slide.safe = Some(safe);
        }
        let chosen = self.editor.borrow().slide.chosen.clone();
        model.set_placed(
            chosen
                .as_deref()
                .is_some_and(|id| at(&slide_level, &["layers", id, "frame"]).is_some()),
        );
        self.show_places(None, &placement::Guides::default());
    }

    /// Shows the boxes: the chosen one (at `live` while it is dragged),
    /// the others, and the `guides` it sits on.
    fn show_places(&self, live: Option<Placed>, guides: &placement::Guides) {
        let model = self.slide_model();
        let (chosen, others) = {
            let view = self.editor.borrow();
            let chosen = view
                .slide
                .chosen
                .as_ref()
                .and_then(|id| view.slide.boxes.iter().find(|(b, _)| b == id))
                .map(|(_, placed)| *placed);
            let others: Vec<crate::PlacedBox> = view
                .slide
                .boxes
                .iter()
                .filter(|(id, _)| Some(id) != view.slide.chosen.as_ref())
                .map(|(_, placed)| super::boxes::shown(*placed))
                .collect();
            (chosen, others)
        };
        let shown = live.or(chosen);
        model.set_place_shown(shown.is_some());
        model.set_place(super::boxes::shown(shown.unwrap_or_default()));
        model.set_place_others(ModelRc::new(VecModel::from(others)));
        model.set_place_guides_x(super::boxes::lines(&guides.x));
        model.set_place_guides_y(super::boxes::lines(&guides.y));
        model.set_place_readout(
            shown
                .map_or_else(String::new, |p| super::boxes::readout(&self.text, p))
                .into(),
        );
    }

    /// The boxes and the chosen one's index.
    fn place_boxes(&self) -> (Vec<Placed>, Option<usize>) {
        let view = self.editor.borrow();
        let boxes: Vec<Placed> = view.slide.boxes.iter().map(|(_, p)| *p).collect();
        let chosen = view
            .slide
            .chosen
            .as_ref()
            .and_then(|id| view.slide.boxes.iter().position(|(b, _)| b == id));
        (boxes, chosen)
    }

    /// The layer of box `i`.
    fn place_id(&self, i: usize) -> Option<String> {
        self.editor
            .borrow()
            .slide
            .boxes
            .get(i)
            .map(|(id, _)| id.clone())
    }

    /// The pointer went down at `point` on the slide (`size` pixels on
    /// screen): the box there is chosen, and what is held of it is
    /// returned as `BoxEditor` numbers it.
    fn place_press(&self, point: (f32, f32), size: (f32, f32)) -> i32 {
        let (boxes, chosen) = self.place_boxes();
        let hit = super::boxes::hit_among(&boxes, chosen, point, size);
        let Some(((i, grab), id)) = hit.and_then(|(i, grab)| Some(((i, grab), self.place_id(i)?)))
        else {
            self.editor.borrow_mut().slide.dragged = None;
            return -1;
        };
        {
            let mut view = self.editor.borrow_mut();
            view.slide.chosen = Some(id.clone());
            view.slide.dragged = Some((id, boxes[i], size));
        }
        if chosen != Some(i) {
            self.show_slide_props();
        }
        grab.number()
    }

    /// Tab (`forward`) or Shift+Tab: chooses the next or previous box.
    /// False past the last (or first), so the keyboard moves on.
    fn place_next(&self, forward: bool) -> bool {
        let (boxes, chosen) = self.place_boxes();
        let next = match (chosen, forward) {
            (None, _) if !boxes.is_empty() => Some(0),
            (Some(i), true) if i + 1 < boxes.len() => Some(i + 1),
            (Some(i), false) if i > 0 => Some(i - 1),
            _ => None,
        };
        let Some(id) = next.and_then(|i| self.place_id(i)) else {
            return false;
        };
        self.editor.borrow_mut().slide.chosen = Some(id);
        self.show_slide_props();
        true
    }

    /// The chosen box dragged by `delta` (fractions of the slide) holding
    /// `grab`: snapped to the slide's centre lines, its safe area and the
    /// other boxes, shown at once and drawn live, and kept when `last`.
    fn place_drag(&self, grab: i32, delta: (f64, f64), keys: Keys, last: bool) {
        let Some((id, start, (width, height))) = self.editor.borrow().slide.dragged.clone() else {
            return;
        };
        let Some(grab) = Grab::from_number(grab) else {
            return;
        };
        let targets = {
            let view = self.editor.borrow();
            let others: Vec<Placed> = view
                .slide
                .boxes
                .iter()
                .filter(|(b, _)| *b != id)
                .map(|(_, p)| *p)
                .collect();
            Targets::new(view.slide.safe, &others)
        };
        let reach = super::boxes::reach(super::boxes::SNAP_REACH, width, height);
        let (placed, guides) = placement::snapped(start, grab, delta, keys, &targets, reach);
        if last {
            self.editor.borrow_mut().slide.dragged = None;
            self.show_places(Some(placed), &placement::Guides::default());
            self.place_put(&id, placed);
        } else {
            self.show_places(Some(placed), &guides);
            self.place_live(&id, placed);
        }
    }

    /// An arrow key moved the chosen box by (`dx`, `dy`), fractions of the
    /// slide.
    fn place_nudge(&self, dx: f64, dy: f64) {
        let (boxes, chosen) = self.place_boxes();
        let Some((i, id)) = chosen.and_then(|i| Some((i, self.place_id(i)?))) else {
            return;
        };
        let placed = placement::drag(boxes[i], Grab::Move, dx, dy, Keys::default());
        self.place_put(&id, placed);
    }

    /// A Position field typed: 0 X, 1 Y, 2 width, 3 height, in percent of
    /// the slide.
    fn place_typed(&self, field: i32, value: f64) {
        let (boxes, chosen) = self.place_boxes();
        let Some((i, id)) = chosen.and_then(|i| Some((i, self.place_id(i)?))) else {
            return;
        };
        let mut placed = boxes[i];
        let value = value.clamp(0.0, 100.0) / 100.0;
        match field {
            0 => placed.x = value.min(1.0 - placed.w).max(0.0),
            1 => placed.y = value.min(1.0 - placed.h).max(0.0),
            2 => {
                placed.w = value.clamp(
                    placement::SMALLEST,
                    (1.0 - placed.x).max(placement::SMALLEST),
                );
            }
            _ => {
                placed.h = value.clamp(
                    placement::SMALLEST,
                    (1.0 - placed.y).max(placement::SMALLEST),
                );
            }
        }
        self.place_put(&id, placed);
    }

    /// Draws the slide with layer `id` at `placed`, while it is dragged.
    fn place_live(&self, id: &str, placed: Placed) {
        let Some((section, index)) = self.editor.borrow().slide.current.clone() else {
            return;
        };
        let item = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .map(|d| d.item().clone());
        let scope = Scope::Slide {
            section: section.clone(),
            index,
        };
        let change = json!({"layers": {id: placed.frame()}});
        if let Some(mut item) = item
            && item_edit::change_overrides(&mut item, &scope, &change).is_ok()
        {
            self.show_live_slide(&item, &section, index);
        }
    }

    /// Puts layer `id`'s box at `placed` and keeps it. The box is moved
    /// here at once, so a key pressed before the change comes back moves
    /// it on from there, not from where it was.
    fn place_put(&self, id: &str, placed: Placed) {
        if let Some(entry) = self
            .editor
            .borrow_mut()
            .slide
            .boxes
            .iter_mut()
            .find(|(b, _)| b == id)
        {
            entry.1 = placed;
        }
        self.place_keep(id, &placed.frame());
    }

    /// Keeps `change` (a frame change) to layer `id` on this slide only,
    /// through `editor.change_slide`: one step for Undo.
    fn place_keep(&self, id: &str, change: &Value) {
        let Some((section, index)) = self.editor.borrow().slide.current.clone() else {
            return;
        };
        self.dispatch(
            ChangeSlide {
                apply_to: SlideScope::Slide,
                changes: json!({"layers": {id: change}}),
                section: Some(section.as_str().to_owned()),
                slide: Some(index),
            }
            .into(),
        );
    }
}

/// Whether `changes` places a box by hand (or takes its place away), as
/// dragging a custom slide's box does.
fn is_placement(changes: &Value) -> bool {
    changes
        .get("layers")
        .and_then(Value::as_object)
        .is_some_and(|layers| {
            layers.values().any(|change| {
                change
                    .get("frame")
                    .is_some_and(|f| f.is_null() || f.get("area").is_some())
            })
        })
}

/// What `changes` changes, whatever to: its keys, and theirs.
fn shape(changes: &Value) -> String {
    changes.as_object().map_or_else(String::new, |map| {
        map.iter()
            .map(|(key, value)| format!("{key}{{{}}}", shape(value)))
            .collect::<Vec<_>>()
            .join(",")
    })
}

/// `changes` with its `words` (changes to the words' text layer) written
/// as a change to that layer, which is `words`.
fn with_words(changes: &Value, words: Option<&str>) -> Value {
    let Some(map) = changes.as_object() else {
        return changes.clone();
    };
    let mut out: Map<String, Value> = map.clone();
    if let Some(change) = out.remove("words")
        && let Some(words) = words
    {
        let layers = out
            .entry("layers".to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(layers) = layers.as_object_mut() {
            layers.insert(words.to_owned(), change);
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_changes_go_to_the_words_layer() {
        let changes = json!({"words": {"opacity": 0.5}, "footer": false});
        assert_eq!(
            with_words(&changes, Some("lyrics")),
            json!({"layers": {"lyrics": {"opacity": 0.5}}, "footer": false})
        );
    }

    #[test]
    fn every_key_can_be_reset_and_is_found_where_it_is_set() {
        for (_, keys) in GROUPS {
            for key in keys {
                let reset = reset_change(key, "lyrics", None)
                    .unwrap_or_else(|| panic!("{key} has no reset"));
                assert!(reset.is_object(), "{key}");
            }
        }
        let level = json!({
            "layers": {"lyrics": {"format": {"size": 0.05, "shadow": {"x": 0.1}}, "rotation": 4}},
            "background": {"filters": [{"type": "blur", "radius": 0.01}]},
            "footer": false,
        });
        let keys = level_keys(&level, "lyrics");
        for key in ["size", "shadow", "shadow-x", "rotation", "blur", "footer"] {
            assert!(keys.contains(&key), "{key} in {keys:?}");
        }
        assert!(!keys.contains(&"colour"));
        assert_eq!(key_list(["a", "b"]), ",a,b,");
    }

    #[test]
    fn restoring_a_group_resets_only_its_own_values() {
        let level = json!({
            "layers": {"lyrics": {
                "opacity": 0.8,
                "format": {"size": 0.05, "color": "#FFD36E", "outline": {"width": 0.02}},
            }},
            "background": {"kind": "colour", "color": "#112233",
                "filters": [{"type": "blur", "radius": 0.01}, {"type": "sepia", "amount": 1}]},
            "footer": false,
        });
        let typography = group_reset(SlideGroup::Typography, &level, "lyrics").unwrap();
        assert_eq!(
            typography,
            json!({"layers": {"lyrics": {"format": {"size": null, "color": null, "outline": null}}}})
        );
        let text_box = group_reset(SlideGroup::TextBox, &level, "lyrics").unwrap();
        assert_eq!(text_box, json!({"layers": {"lyrics": {"opacity": null}}}));
        // Every effect offered goes; a filter the editor doesn't offer is
        // kept.
        let effects = group_reset(SlideGroup::Effects, &level, "lyrics").unwrap();
        assert_eq!(
            effects,
            json!({"background": {"filters": [{"type": "sepia", "amount": 1}]}})
        );
        let background = group_reset(SlideGroup::Background, &level, "lyrics").unwrap();
        assert_eq!(background["background"]["kind"], Value::Null);
        assert!(background["background"].get("filters").is_none());
        assert_eq!(
            group_reset(SlideGroup::Footer, &level, "lyrics"),
            Some(json!({"footer": null}))
        );
        assert_eq!(group_reset(SlideGroup::Slide, &level, "lyrics"), None);
        assert_eq!(group_reset(SlideGroup::Footer, &json!({}), "lyrics"), None);
        // The outline's own reset leaves the size and colour alone.
        assert_eq!(
            group_reset(SlideGroup::Outline, &level, "lyrics"),
            Some(json!({"layers": {"lyrics": {"format": {"outline": null}}}}))
        );
        assert_eq!(group_reset(SlideGroup::Shadow, &level, "lyrics"), None);
    }

    #[test]
    fn resetting_one_effect_keeps_the_others() {
        let own = vec![
            json!({"type": "blur", "radius": 0.01}),
            json!({"type": "brightness", "amount": 0.5}),
        ];
        assert_eq!(
            reset_change("blur", "lyrics", Some(&own)),
            Some(json!({"background": {"filters": [{"type": "brightness", "amount": 0.5}]}}))
        );
        assert_eq!(
            reset_change("blur", "lyrics", Some(&own[..1].to_vec())),
            Some(json!({"background": {"filters": null}}))
        );
    }
}
