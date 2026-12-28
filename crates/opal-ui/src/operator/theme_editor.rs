//! The Theme page of the editor: a theme drawn large at the chosen screen
//! shape with the other shapes beside it, and an inspector with its
//! background, text, footer and transition.
//!
//! Every change is made to the editor's draft, as in the song editor:
//! Save writes the theme to the library, Cancel throws the changes away,
//! and closing with changes asks first. Undo and Redo (here and in the
//! Edit menu) step through the changes to the draft. Sliders and dragging
//! the text box draw the change live and keep it when let go.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "picture sizes are a few thousand pixels; the inspector's numbers are small"
)]

use std::collections::BTreeMap;

use opal_api::{GetSettings, OutputId, ResetThemeGroup, ThemeGroup};
use opal_model::Item;
use opal_model::theme::edit::{self, Background, BackgroundKind};
use opal_model::theme::{
    Colour, DEFAULT_GRADIENT_DURATION, Focus, Gradient, GradientAnimation, GradientMotion,
    GradientStop, GradientType, LayerId, MediaFit, Rect, SafeArea, TransitionType,
};
use serde_json::{Value, json};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{Operator, preview, spawn};
use crate::editing::draft::Draft;
use crate::editing::theme::{self, Number, TextLook};
use crate::editing::theme_groups;
use crate::{
    ThemeEditorModel, ThemeLabels, ThemeShapeOffer, ThemeStop, ThemeSwatch, ThemeText, ThemeThumb,
};

/// The theme editor's own state, beside the editor's copy of the theme.
#[derive(Default)]
pub(super) struct ThemeEditorView {
    /// The screen shape shown large, in [`Self::shapes`].
    aspect: usize,
    /// The shapes shown beside 16:9, as this computer remembers them.
    extra_shapes: Vec<(u32, u32)>,
    /// The area the ribbon changes: a text layer or a picture.
    text_layer: Option<LayerId>,

    /// The last problem, as shown.
    pub(super) problem: String,
    /// The background video's file isn't in the library.
    pub(super) video_missing: bool,
    /// Draws the pictures.
    pub previewer: preview::Previewer,
    /// The main output's safe area, once read.
    safe: Option<SafeArea>,
    /// This computer's footer template for songs, once read (empty for
    /// Opal's standard footer).
    pub(super) footer: String,
    /// Every font family on this computer, once read.
    pub(super) installed: Option<Vec<String>>,
    /// The fonts offered, as shown.
    fonts: Vec<String>,
    /// The theme as drawn while a slider or the box is dragged.
    pub(super) live: Option<Item>,
    /// A live change waits to be drawn: a drag draws at most once a frame,
    /// with its latest value, however many moves arrive meanwhile.
    canvas_soon: bool,
    /// The changes made to the draft, for Undo and Redo.
    pub(super) history: History,
    /// Names of files chosen in this session, by asset.
    names: BTreeMap<String, String>,
    /// What the shown layer looks like, for changes that need the rest of
    /// an outline or shadow.
    look: Option<TextLook>,
    /// What is typed in the transitions expander's search.
    transition_search: String,
    /// The shown layer's box and area, in canvas pixels, and the canvas.
    geometry: Option<(Rect, Rect, opal_model::theme::Size)>,
    /// Where the box was when the pointer went down on it, and the
    /// canvas's size in pixels on screen, while it is dragged.
    box_drag: Option<(opal_model::theme::placement::Placed, (f32, f32))>,
}

/// A change the theme editor makes.
#[derive(Clone)]
enum Change {
    /// To the theme's own settings.
    Theme(Value),
    /// To a layer.
    Layer { layer: String, changes: Value },
    /// To the background.
    Background(Box<Background>),
    /// A layer added over the shared layers.
    Add(Box<opal_model::theme::Layer>),
    /// A layer taken away.
    Remove(LayerId),
    /// A group put back as a new theme has it: one step of its own in
    /// Undo, never joined to the changes around it.
    Restore(ThemeGroup, Box<Change>),
    /// Several changes made as one step.
    Batch(Vec<Change>),
}

impl Change {
    /// Makes the change to `item`, as the core will.
    fn apply(&self, item: &mut Item) -> Result<(), edit::EditError> {
        match self {
            Self::Theme(changes) => edit::change_theme(edit::content_mut(item)?, changes),
            Self::Layer { layer, changes } => {
                edit::change_layer(edit::content_mut(item)?, layer, changes)
            }
            Self::Background(background) => edit::set_background(item, (**background).clone()),
            Self::Add(layer) => {
                edit::add_layer(edit::content_mut(item)?, (**layer).clone())?;
                edit::refresh_assets(item);
                Ok(())
            }
            Self::Remove(id) => {
                edit::remove_layer(edit::content_mut(item)?, id)?;
                edit::refresh_assets(item);
                Ok(())
            }
            Self::Restore(_, change) => change.apply(item),
            Self::Batch(changes) => changes.iter().try_for_each(|change| change.apply(item)),
        }
    }

    /// What it changes, so a run of changes to one control (a slider
    /// being dragged, say) undoes in one step.
    fn key(&self) -> String {
        let keys = |v: &Value| -> String {
            v.as_object().map_or_else(String::new, |o| {
                o.keys().cloned().collect::<Vec<_>>().join(",")
            })
        };
        match self {
            // A part of a passage or a song: each control on its own.
            Self::Theme(changes)
                if changes.get("bible").is_some() || changes.get("song").is_some() =>
            {
                format!("theme:{changes}")
                    .split(':')
                    .take(4)
                    .collect::<Vec<_>>()
                    .join(":")
            }
            // One of the theme's colours: each on its own.
            Self::Theme(changes) if changes.get("palette").is_some_and(Value::is_object) => {
                format!("theme:palette:{}", keys(&changes["palette"]))
            }
            Self::Theme(changes) => format!("theme:{}", keys(changes)),
            Self::Layer { layer, changes, .. } => format!("layer:{layer}:{}", keys(changes)),
            Self::Background(background) => format!("background:{:?}", background.kind),
            Self::Add(layer) => format!("add:{}", layer.id.as_str()),
            Self::Remove(id) => format!("remove:{}", id.as_str()),
            Self::Restore(group, _) => format!("restore:{}", group.name()),
            Self::Batch(changes) => changes.iter().map(Self::key).collect::<Vec<_>>().join("+"),
        }
    }
}

/// The changes to a draft that Undo and Redo step through: the draft
/// theme's here, and an item's in the song and slides editor
/// (`editor.rs`), each kept as the draft was before the change.
pub(super) struct History<T = Item> {
    undo: Vec<T>,
    redo: Vec<T>,
    /// The last change kept: what it changed, and when.
    last: Option<(String, std::time::Instant)>,
}

/// Changes to the same thing this close together undo as one.
const RUN: std::time::Duration = std::time::Duration::from_millis(1200);
/// How many changes Undo goes back.
const DEPTH: usize = 200;

impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            last: None,
        }
    }
}

impl<T> History<T> {
    /// Notes a change made to the draft, which was `before`. Changes with
    /// the same `key` close together are one step; an empty key is always
    /// a step of its own.
    pub(super) fn record(&mut self, key: String, before: T) {
        let now = std::time::Instant::now();
        let same_run = !key.is_empty()
            && self
                .last
                .as_ref()
                .is_some_and(|(last, at)| *last == key && now.duration_since(*at) < RUN);
        if !same_run || self.undo.is_empty() {
            self.undo.push(before);
            if self.undo.len() > DEPTH {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last = Some((key, now));
    }

    /// The draft before the last change, given the draft `now`.
    pub(super) fn undo(&mut self, now: T) -> Option<T> {
        let back = self.undo.pop()?;
        self.redo.push(now);
        self.last = None;
        Some(back)
    }

    /// The draft after the last change undone, given the draft `now`.
    pub(super) fn redo(&mut self, now: T) -> Option<T> {
        let forward = self.redo.pop()?;
        self.undo.push(now);
        self.last = None;
        Some(forward)
    }

    /// Forgets every change, as when another item opens.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Ends the run of changes, so the next is a step of its own.
    pub(super) fn end_run(&mut self) {
        self.last = None;
    }

    /// Whether there is a change to undo, and one to redo.
    pub(super) const fn can(&self) -> (bool, bool) {
        (!self.undo.is_empty(), !self.redo.is_empty())
    }
}

const SWATCHES: [&str; 40] = [
    "#FFFFFF", "#E6E6E6", "#BFBFBF", "#999999", "#666666", "#404040", "#1A1A1A", "#000000",
    "#FF3B30", "#FF9500", "#FFCC00", "#34C759", "#00C7BE", "#32ADE6", "#007AFF", "#AF52DE",
    "#8E1B1B", "#A35200", "#9A7B00", "#1E7B34", "#00736E", "#1F5F8B", "#1C3F94", "#5B2A86",
    "#FFD6D3", "#FFE4C2", "#FFF2B3", "#D4F5DC", "#C9F2EF", "#CFEAF8", "#CCE0FF", "#EBD9F5",
    "#0B1020", "#101820", "#24426B", "#2F6F73", "#8FC1B5", "#F4EFE6", "#FFD36E", "#C9D6EA",
];
/// How many frames a played transition has.
const FRAMES: usize = 24;
pub(super) const FITS: [MediaFit; 3] = [MediaFit::Cover, MediaFit::Contain, MediaFit::Stretch];

pub(super) fn colour(text: &str) -> slint::Color {
    Colour::parse(text).map_or(slint::Color::from_argb_u8(0, 0, 0, 0), |c| {
        slint::Color::from_argb_u8(c.a, c.r, c.g, c.b)
    })
}

/// The colour without its opacity, as the field shows it.
pub(super) fn opaque_hex(text: &str) -> String {
    Colour::parse(text).map_or_else(
        || text.to_owned(),
        |c| format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b),
    )
}

fn strings(list: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        list.into_iter().map(SharedString::from).collect::<Vec<_>>(),
    ))
}

fn index(i: usize) -> i32 {
    i32::try_from(i).unwrap_or(0)
}

/// A picture size of about `area` pixels with the shape `w`:`h`.
pub(super) fn size_for(w: u32, h: u32, area: f64) -> (u32, u32) {
    let ratio = f64::from(w) / f64::from(h);
    let width = (area * ratio).sqrt();
    (
        (width.round() as u32).max(16),
        ((width / ratio).round() as u32).max(16),
    )
}

impl Operator {
    fn theme_editor_model(&self) -> ThemeEditorModel<'_> {
        self.editor_window.global::<ThemeEditorModel<'_>>()
    }

    #[allow(clippy::too_many_lines, reason = "one label a line")]
    pub(super) fn set_theme_editor_texts(&self) {
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        let model = self.theme_editor_model();
        let l = |id: &str| t(&format!("theme-editor-{id}"));
        let restore = |id: &str| -> SharedString {
            self.text
                .text_with("editor-restore-group", &[("group", &l(id))])
                .into()
        };
        model.set_labels(ThemeLabels {
            background: l("background"),
            text: l("text"),
            footer: l("footer"),
            transition: l("transition"),
            pages: l("pages"),
            shapes: l("shapes"),
            guides: l("guides"),
            undo: l("undo"),
            redo: l("redo"),
            kind: l("kind"),
            colour: l("colour"),
            gradient_type: l("gradient-type"),
            angle: l("angle"),
            centre: l("centre"),
            stops: l("stops"),
            add_stop: l("add-stop"),
            remove_stop: l("remove-stop"),
            gradient_animation: l("gradient-animation"),
            gradient_motion: l("gradient-motion"),
            gradient_duration: l("gradient-duration"),
            file: l("file"),
            choose_picture: l("choose-picture"),
            choose_video: l("choose-video"),
            choose_feed: l("choose-feed"),
            live_feed: l("live-feed"),
            fit: l("fit"),
            focus: l("focus"),
            focus_hint: l("focus-hint"),
            playback: l("playback"),
            play_video: l("play-video"),
            pause_video: l("pause-video"),
            video_start: l("video-start"),
            video_end: l("video-end"),
            layer: l("layer"),
            font_group: l("font-group"),
            font: l("font"),
            weight: l("weight"),
            italic: l("italic"),
            size: l("size"),
            caps: l("caps"),
            lines: l("lines"),
            paragraph: l("paragraph"),
            align: l("align"),
            valign: l("valign"),
            line_height: l("line-height"),
            letter_spacing: l("letter-spacing"),
            outline: l("outline"),
            width: l("width"),
            shadow: l("shadow"),
            across: l("across"),
            down: l("down"),
            blur: l("blur"),
            fitting: l("fitting"),
            fit_mode: l("fit-mode"),
            smallest: l("smallest"),
            largest: l("largest"),
            consistent: l("consistent"),
            position: l("position"),
            left: l("left"),
            top: l("top"),
            box_width: l("box-width"),
            box_height: l("box-height"),
            safe: l("safe"),
            restore: t("editor-restore"),
            restore_background: restore("background"),
            restore_font: restore("font-group"),
            restore_paragraph: restore("paragraph"),
            restore_outline: restore("outline"),
            restore_shadow: restore("shadow"),
            restore_fitting: restore("fitting"),
            restore_position: restore("position"),
            restore_transition: restore("transition"),

            add_shape: l("add-shape"),
            remove_shape: l("remove-shape"),
            custom_shape: l("custom-shape"),
            shape_width: l("shape-width"),
            shape_height: l("shape-height"),
            add: l("add"),
            no_text: l("no-text"),
            effect: l("effect"),
            seconds: l("seconds"),
            seconds_unit: l("seconds-unit"),
            points: t("unit-points"),
            size_help: l("size-help"),
            direction: l("direction"),
            opacity: l("opacity"),
            hex: l("hex"),
            move_box: l("move-box"),
            play: l("play"),
            animate_footer: l("animate-footer"),
            small: l("small"),
            inspector_width: l("inspector-width"),
        });
        let list = |ids: &[&str]| {
            strings(
                ids.iter()
                    .map(|id| self.text.text(&format!("theme-editor-{id}"))),
            )
        };
        let r = |id: &str| t(&format!("theme-ribbon-{id}"));
        model.set_ribbon(crate::ThemeRibbonLabels {
            group_area: r("group-area"),
            area: r("area"),
            remove_area: r("remove-area"),
            fixed_words: l("placeholder-custom"),
            spacing: r("spacing"),
            fitting_options: r("fitting-options"),
            group_text_areas: r("group-text-areas"),
            group_pictures: r("group-pictures"),
            logo: r("logo"),
            picture: r("picture"),
            group_footer: l("footer"),
            footer_tip: r("footer-tip"),
            group_options: r("group-options"),
            group_safe_area: r("group-safe-area"),
            reset_position: r("reset-position"),
            picture_note: r("picture-note"),
            group_text_style: r("group-text-style"),
            clear: r("clear"),
            larger: r("larger"),
            smaller: r("smaller"),
            size_same: r("size-same"),
            font_same: r("font-same"),
            tab_bible: r("tab-bible"),
            tab_song: r("tab-song"),
            group_words_of_jesus: r("group-words-of-jesus"),
            group_headings: r("group-headings"),
            group_footnotes: r("group-footnotes"),
            group_section_label: r("group-section-label"),
            show: r("show"),
            rule: r("rule"),
            continued: r("continued"),
            colours: r("colours"),
            palettes: r("palettes"),
            reset_colours: r("reset-colours"),
        });
        model.set_insert_taken_text(t("theme-ribbon-insert-taken"));
        model.set_insert_names(list(&[
            "placeholder-title",
            "placeholder-secondary",
            "placeholder-slide-number",
            "placeholder-custom",
            "placeholder-clock",
            "placeholder-next",
            "placeholder-reference",
            "placeholder-footnotes",
        ]));
        model.set_kinds(list(&[
            "kind-colour",
            "kind-gradient",
            "kind-picture",
            "kind-video",
            "kind-feed",
            "kind-transparent",
        ]));
        model.set_gradient_types(list(&["gradient-linear", "gradient-radial"]));
        model.set_gradient_motions(list(&[
            "gradient-motion-wave",
            "gradient-motion-flow",
            "gradient-motion-swirl",
            "gradient-motion-pulse",
        ]));
        model.set_fits(list(&["fit-cover", "fit-contain", "fit-stretch"]));
        model.set_anchor_names(strings(theme::ANCHORS.iter().map(|id| self.text.text(id))));
        model.set_caps(list(&["caps-none", "caps-all", "caps-small"]));
        model.set_lines(list(&["lines-none", "lines-underline", "lines-strike"]));
        model.set_positions(list(&["position-normal", "position-super", "position-sub"]));
        model.set_fit_modes(list(&["fit-fixed", "fit-shrink", "fit-fill"]));
        model.set_aligns(list(&[
            "align-start",
            "align-centre",
            "align-end",
            "align-justify",
        ]));
        model.set_valigns(list(&["valign-start", "valign-centre", "valign-end"]));
        model.set_transitions(strings(
            theme::TRANSITIONS
                .iter()
                .map(|kind| self.text.text(&format!("transition-{}", kind.as_str()))),
        ));
        model.set_swatches(ModelRc::new(VecModel::from(
            SWATCHES
                .iter()
                .map(|hex| ThemeSwatch {
                    colour: colour(hex),
                    hex: (*hex).into(),
                })
                .collect::<Vec<_>>(),
        )));
    }

    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    pub(super) fn connect_theme_editor(&self) {
        let model = self.theme_editor_model();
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
        on!(on_aspect_chosen, |aspect| o => {
            let count = o.editor.borrow().theme_editor.shapes().len();
            let aspect = usize::try_from(aspect).unwrap_or(0).min(count - 1);
            o.editor.borrow_mut().theme_editor.aspect = aspect;
            o.show_theme_editor();
        });
        on!(on_guides_toggled, |_on| o => o.show_theme_editor());
        on!(on_add_shape, |w, h| o => o.theme_editor_add_shape(w, h));
        on!(on_remove_shape, |i| o => o.theme_editor_remove_shape(i));
        on!(on_undo, | | o => o.theme_editor_history(false));
        on!(on_redo, | | o => o.theme_editor_history(true));
        on!(on_kind_chosen, |kind| o => o.theme_editor_kind(kind));
        on!(on_bg_colour_picked, |hex, alpha| o => o.theme_editor_bg_colour(&hex, alpha));
        on!(on_gradient_type_chosen, |kind| o => o.theme_editor_gradient(true, |g| {
            if kind == 1 {
                g.gradient_type = GradientType::Radial;
                g.radius = g.radius.or(Some(1.0));
            } else {
                g.gradient_type = GradientType::Linear;
                g.angle = g.angle.or(Some(180.0));
            }
        }));
        on!(on_gradient_angle_changed, |angle, last| o => o.theme_editor_gradient(last, |g| {
            g.angle = Some(theme::round(f64::from(angle), 1));
        }));
        on!(on_gradient_centre_set, |x, y| o => o.theme_editor_gradient(true, |g| {
            g.centre = Some(Focus {
                x: Some(theme::round(f64::from(x), 3)),
                y: Some(theme::round(f64::from(y), 3)),
                extra: opal_model::Extra::new(),
            });
        }));
        on!(on_stop_colour_picked, |i, hex, alpha| o => {
            if let Some(hex) = picked(&hex, alpha) {
                o.theme_editor_gradient(true, |g| {
                    if let Some(stop) = usize::try_from(i).ok().and_then(|i| g.stops.get_mut(i)) {
                        stop.color.clone_from(&hex);
                    }
                });
            }
        });
        on!(on_stop_moved, |i, at, last| o => o.theme_editor_gradient(last, |g| {
            if let Some(stop) = usize::try_from(i).ok().and_then(|i| g.stops.get_mut(i)) {
                stop.at = theme::round(f64::from(at), 3);
            }
            if last {
                g.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
            }
        }));
        on!(on_add_stop, | | o => o.theme_editor_gradient(true, add_stop));
        on!(on_remove_stop, |i| o => o.theme_editor_gradient(true, |g| {
            if g.stops.len() > 2 && let Ok(i) = usize::try_from(i) && i < g.stops.len() {
                g.stops.remove(i);
            }
        }));
        on!(on_gradient_animated_toggled, |on| o => o.theme_editor_gradient(true, |g| {
            toggle_gradient_animation(g, on);
        }));
        on!(on_gradient_motion_chosen, |motion| o => o.theme_editor_gradient(true, |g| {
            set_gradient_motion(g, motion);
        }));
        on!(on_gradient_duration_changed, |seconds, last| o => o.theme_editor_gradient(last, |g| {
            set_gradient_duration(g, seconds);
        }));
        on!(on_choose_media, | | o => {
            match o.background().map(|b| b.kind) {
                Some(BackgroundKind::Feed) => o.theme_editor_choose_feed(),
                kind => o.theme_editor_choose_media(kind == Some(BackgroundKind::Video)),
            }
        });
        on!(on_fit_chosen, |fit| o => {
            if let Some(mut background) = o.background() {
                background.fit = usize::try_from(fit).ok().and_then(|i| FITS.get(i)).cloned();
                o.theme_editor_change(Change::Background(Box::new(only_kind(background))), true);
            }
        });
        on!(on_focus_set, |x, y| o => {
            if let Some(background) = o.background() {
                let mut wanted = only_kind(background);
                wanted.focus = Some(Focus {
                    x: Some(theme::round(f64::from(x), 3)),
                    y: Some(theme::round(f64::from(y), 3)),
                    extra: opal_model::Extra::new(),
                });
                o.theme_editor_change(Change::Background(Box::new(wanted)), true);
            }
        });
        on!(on_area_chosen, |i| o => {
            let layer = o.editor.borrow().draft.as_ref().and_then(|draft| {
                let content = theme::content(draft.item())?;
                theme::areas(content)
                    .into_iter()
                    .nth(usize::try_from(i).ok()?)
                    .map(|area| area.id)
            });
            o.editor.borrow_mut().theme_editor.text_layer = layer;
            o.show_theme_editor();
        });
        on!(on_insert_area, |key| o => o.theme_editor_insert(&key));
        on!(on_remove_area, | | o => o.theme_editor_remove_area());
        on!(on_area_text_edited, |text| o => {
            o.theme_editor_layer(json!({"text": text.as_str()}), true);
        });
        on!(on_footer_toggled, |on| o => o.theme_editor_footer(on));
        on!(on_tab_chosen, | | o => o.show_theme_editor());
        on!(on_part_flag, |part, key, on| o => {
            if let Some(change) = theme::part_change(&part, &key, json!(on)) {
                o.theme_editor_change(Change::Theme(change), true);
            }
        });
        on!(on_palette_colour, |index, hex| o => {
            let key = usize::try_from(index)
                .ok()
                .and_then(|i| opal_model::theme::PaletteKey::ALL.get(i).cloned());
            match (key, picked(&hex, 1.0).filter(|h| opal_model::text::is_colour(h))) {
                (Some(key), Some(hex)) => o.theme_editor_change(
                    Change::Theme(json!({"palette": {key.as_str(): hex}})),
                    true,
                ),
                _ => o.theme_editor_problem("theme-editor-problem-colour"),
            }
        });
        on!(on_palette_chosen, |index| o => {
            if let Some((_, palette)) = usize::try_from(index)
                .ok()
                .and_then(|i| theme_palettes(&o.text).into_iter().nth(i))
            {
                o.theme_editor_change(Change::Theme(json!({"palette": palette})), true);
            }
        });
        on!(on_palette_reset, | | o => {
            let saved = o
                .editor
                .borrow()
                .draft
                .as_ref()
                .and_then(crate::editing::draft::Draft::saved_item);
            let palette = saved.and_then(|item| match item.body {
                opal_model::Body::Theme { content, .. } => content.palette,
                _ => None,
            });
            o.theme_editor_change(Change::Theme(json!({"palette": palette})), true);
        });
        on!(on_part_colour, |part, hex| o => {
            match picked(&hex, 1.0).and_then(|hex| theme::part_change(&part, "color", json!(hex))) {
                Some(change) => o.theme_editor_change(Change::Theme(change), true),
                None => o.theme_editor_problem("theme-editor-problem-colour"),
            }
        });
        on!(on_part_choice, |part, key, i| o => {
            let fonts = o.editor.borrow().theme_editor.fonts.clone();
            let font = o.editor.borrow().theme_editor.look.as_ref().map(|look| look.font.clone());
            let weights = font.map_or_else(Vec::new, |f| opal_render::fonts::family_weights(&f));
            let value = usize::try_from(i).ok().and_then(|i| match key.as_str() {
                "font" => fonts.get(i).map(|f| json!(f)),
                "weight" => weights.get(i).map(|w| json!(w)),
                "caps" => ["none", "all", "small"].get(i).map(|c| json!(c)),
                _ => None,
            });
            if let Some(change) = value.and_then(|v| theme::part_change(&part, &key, v)) {
                o.theme_editor_change(Change::Theme(change), true);
            }
        });
        on!(on_part_number, |part, key, value| o => {
            // Sizes are points on a screen 1080 pixels high.
            let size = theme::round(f64::from(value) / 1080.0, 5);
            if key == "size"
                && let Some(change) = theme::part_change(&part, "size", json!(size))
            {
                o.theme_editor_change(Change::Theme(change), true);
            }
        });
        on!(on_part_text, |part, key, text| o => {
            if let Some(change) = theme::part_change(&part, &key, json!(text.as_str())) {
                o.theme_editor_change(Change::Theme(change), true);
            }
        });
        on!(on_effect_changed, |key, value, last| o => {
            o.theme_editor_effect(&key, f64::from(value), last);
        });
        on!(on_transitions_searched, |typed| o => {
            o.editor.borrow_mut().theme_editor.transition_search = typed.to_string();
            o.show_theme_editor();
        });
        on!(on_text_number, |key, value, last| o => {
            let look = o.editor.borrow().theme_editor.look.clone();
            if let (Some(number), Some(look)) = (Number::from_key(&key), look) {
                o.theme_editor_layer(theme::number_change(number, f64::from(value), &look), last);
            }
        });
        on!(on_text_flag, |key, on| o => {
            let look = o.editor.borrow().theme_editor.look.clone();
            if let Some(change) = look.and_then(|look| theme::flag_change(&key, on, &look)) {
                o.theme_editor_layer(change, true);
            }
        });
        on!(on_text_choice, |key, i| o => {
            let fonts = o.editor.borrow().theme_editor.fonts.clone();
            let font = o.editor.borrow().theme_editor.look.as_ref().map(|look| look.font.clone());
            let weights = font.map_or_else(Vec::new, |f| opal_render::fonts::family_weights(&f));
            let change = usize::try_from(i)
                .ok()
                .and_then(|i| theme::choice_change(&key, i, &fonts, &weights));
            if let Some(change) = change {
                o.theme_editor_layer(change, true);
            }
        });
        on!(on_text_colour, |key, hex, alpha| o => {
            let look = o.editor.borrow().theme_editor.look.clone();
            let change = picked(&hex, alpha)
                .zip(look)
                .and_then(|(hex, look)| theme::colour_change(&key, &hex, &look));
            match change {
                Some(change) => o.theme_editor_layer(change, true),
                None => o.theme_editor_problem("theme-editor-problem-colour"),
            }
        });
        model.on_box_grab_at(|b, x, y, w, h| super::boxes::grab_at(&b, (x, y), (w, h)));
        {
            let with = with.clone();
            model.on_box_press(move |x, y, w, h| {
                let grab = std::cell::Cell::new(-1);
                opal_crash::guard(|| {
                    with(&|o: &Operator| grab.set(o.theme_editor_press((x, y), (w, h))));
                });
                grab.get()
            });
        }
        on!(on_box_drag, |grab, dx, dy, shift, alt, command, last| o => {
            o.theme_editor_drag(
                grab,
                (f64::from(dx), f64::from(dy)),
                super::boxes::keys(shift, alt, command),
                last,
            );
        });
        on!(on_box_nudge, |dx, dy| o => o.theme_editor_nudge(f64::from(dx), f64::from(dy)));
        on!(on_position_typed, |field, value| o => o.theme_editor_position(field, f64::from(value)));
        on!(on_safe_toggled, |on| o => {
            o.theme_editor_layer(json!({"frame": {"area": if on { "safe" } else { "canvas" }}}), true);
        });
        on!(on_reset_group, |name| o => {
            if let Some(group) = ThemeGroup::from_name(&name) {
                let layer = if group.is_text() {
                    o.theme_editor_target().map(|(_, id)| id.as_str().to_owned())
                } else {
                    None
                };
                o.dispatch(ResetThemeGroup { group, layer }.into());
            }
        });

        on!(on_transition_chosen, |i| o => o.theme_editor_transition(|t, _| {
            if let Some(kind) = usize::try_from(i).ok().and_then(|i| theme::TRANSITIONS.get(i)) {
                t["type"] = json!(kind.as_str());
                let directions = theme::directions(kind);
                let keep = t
                    .get("direction")
                    .and_then(Value::as_str)
                    .is_some_and(|d| directions.contains(&d));
                if !keep {
                    t.as_object_mut().map(|t| t.remove("direction"));
                }
            }
        }));
        on!(on_seconds_changed, |seconds, last| o => {
            if last {
                o.theme_editor_transition(|t, _| {
                    t["duration"] = json!(theme::round(f64::from(seconds), 1));
                });
            }
        });
        on!(on_play, | | o => o.theme_editor_play());
        on!(on_transition_peek, |i| o => o.theme_editor_peek(i));
        on!(on_video_paused_toggled, | | o => o.toggle_editor_video());
        on!(on_video_time_edited, |key, text| o => o.theme_editor_video_part(&key, &text));
        on!(on_animate_footer_toggled, |on| o => o.theme_editor_transition(|t, _| {
            if on {
                t["animateFooter"] = json!(true);
            } else {
                t.as_object_mut().map(|t| t.remove("animateFooter"));
            }
        }));
        on!(on_direction_chosen, |i| o => o.theme_editor_transition(|t, kind| {
            if let Some(direction) = usize::try_from(i)
                .ok()
                .and_then(|i| theme::directions(kind).get(i))
            {
                t["direction"] = json!(direction);
            }
        }));
    }

    /// The theme shown: the copy being dragged, or the editor's.
    fn theme_editor_item(&self) -> Option<Item> {
        let view = self.editor.borrow();
        let draft = view.draft.as_ref()?;
        if draft.item().kind() != opal_model::Kind::Theme {
            return None;
        }
        Some(
            view.theme_editor
                .live
                .clone()
                .unwrap_or_else(|| draft.item().clone()),
        )
    }

    /// The theme and the id of the layer the ribbon changes: the area
    /// chosen, else the words.
    fn theme_editor_target(&self) -> Option<(opal_model::theme::ThemeContent, LayerId)> {
        let view = self.editor.borrow();
        let content = theme::content(view.draft.as_ref()?.item())?.clone();
        let id = view
            .theme_editor
            .text_layer
            .clone()
            .filter(|id| content.layer(id).is_some())
            .or_else(|| theme::main_layer(&content))?;
        Some((content, id))
    }

    /// Follows the shapes this computer shows beside 16:9
    /// (`layout.set_theme_shapes`).
    pub(super) fn theme_editor_shapes(&self, shapes: &[String]) {
        let shapes: Vec<(u32, u32)> = shapes
            .iter()
            .filter_map(|s| opal_api::parse_shape(s))
            .filter(|&s| s != theme::MAIN_SHAPE)
            .collect();
        {
            let mut view = self.editor.borrow_mut();
            let shown = view
                .theme_editor
                .shapes()
                .get(view.theme_editor.aspect)
                .copied();
            view.theme_editor.extra_shapes = shapes;
            let all = view.theme_editor.shapes();
            view.theme_editor.aspect = shown
                .and_then(|s| all.iter().position(|x| *x == s))
                .unwrap_or(0);
        }
        self.show_theme_editor_offers();
        self.show_theme_editor();
    }

    /// Adds the shape `w`:`h` beside 16:9 and shows it, remembered on this
    /// computer.
    fn theme_editor_add_shape(&self, w: i32, h: i32) {
        let shape = opal_api::parse_shape(&format!("{w}:{h}"));
        let Some(shape) = shape else {
            self.theme_editor_problem("theme-editor-problem-shape");
            return;
        };
        let mut shapes = self.editor.borrow().theme_editor.extra_shapes.clone();
        if shape != theme::MAIN_SHAPE && !shapes.contains(&shape) {
            if shapes.len() >= opal_api::MAX_THEME_SHAPES {
                self.theme_editor_problem("theme-editor-problem-shapes");
                return;
            }
            shapes.push(shape);
        }
        {
            let mut view = self.editor.borrow_mut();
            view.theme_editor.extra_shapes.clone_from(&shapes);
            view.theme_editor.aspect = view
                .theme_editor
                .shapes()
                .iter()
                .position(|s| *s == shape)
                .unwrap_or(0);
        }
        self.theme_editor_remember_shapes(&shapes);
    }

    /// Takes away the shape at `index` in the strip (never 16:9).
    fn theme_editor_remove_shape(&self, index: i32) {
        let Some(extra) = usize::try_from(index).ok().and_then(|i| i.checked_sub(1)) else {
            return;
        };
        let mut shapes = self.editor.borrow().theme_editor.extra_shapes.clone();
        if extra >= shapes.len() {
            return;
        }
        shapes.remove(extra);
        {
            let mut view = self.editor.borrow_mut();
            view.theme_editor.extra_shapes.clone_from(&shapes);
            let count = view.theme_editor.shapes().len();
            if view.theme_editor.aspect > extra {
                view.theme_editor.aspect -= 1;
            }
            view.theme_editor.aspect = view.theme_editor.aspect.min(count - 1);
        }
        self.theme_editor_remember_shapes(&shapes);
    }

    fn theme_editor_remember_shapes(&self, shapes: &[(u32, u32)]) {
        self.show_theme_editor_offers();
        self.show_theme_editor();
        self.dispatch(
            opal_api::SetThemeShapes {
                shapes: shapes.iter().map(|&s| theme::shape_label(s)).collect(),
            }
            .into(),
        );
    }

    /// The common shapes not shown yet, offered for adding.
    fn show_theme_editor_offers(&self) {
        let extra = self.editor.borrow().theme_editor.extra_shapes.clone();
        let offers: Vec<ThemeShapeOffer> = theme::COMMON_SHAPES
            .iter()
            .filter(|s| !extra.contains(s))
            .map(|&(w, h)| ThemeShapeOffer {
                label: theme::shape_label((w, h)).into(),
                w: i32::try_from(w).unwrap_or(1),
                h: i32::try_from(h).unwrap_or(1),
            })
            .collect();
        self.theme_editor_model()
            .set_shape_offers(ModelRc::new(VecModel::from(offers)));
    }

    /// A typed start or end of the background video: a change to the
    /// background layer, undone with the theme editor's other changes.
    fn theme_editor_video_part(&self, key: &str, text: &str) {
        let Some(background) = self.background() else {
            return;
        };
        let layer = {
            let view = self.editor.borrow();
            view.draft
                .as_ref()
                .and_then(|d| theme::content(d.item()))
                .and_then(|c| edit::background_layer(c).map(|i| c.layers[i].id.as_str().to_owned()))
        };
        let Some(layer) = layer else { return };
        match self.video_part_change(key, text, (background.start, background.end)) {
            Ok(changes) => {
                self.theme_editor_model()
                    .set_video_problem(SharedString::new());
                self.theme_editor_change(Change::Layer { layer, changes }, true);
            }
            Err(problem) => self.theme_editor_model().set_video_problem(problem.into()),
        }
    }

    fn background(&self) -> Option<Background> {
        let view = self.editor.borrow();
        theme::content(view.draft.as_ref()?.item()).map(edit::background)
    }

    fn theme_editor_problem(&self, id: &str) {
        self.editor.borrow_mut().theme_editor.problem = self.text.text(id);
        self.show_editor(super::editor::Shown::Status);
        self.show_theme_editor();
    }

    /// Changes the layer the page shows.
    fn theme_editor_layer(&self, changes: Value, last: bool) {
        let Some((_, id)) = self.theme_editor_target() else {
            return;
        };
        self.theme_editor_change(
            Change::Layer {
                layer: id.as_str().to_owned(),
                changes,
            },
            last,
        );
    }

    /// Makes `change` to the draft: to a copy drawn live while something
    /// is dragged, or to the draft itself, which Save writes to the
    /// library and Cancel throws away. Each change kept can be undone.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "callers make the change to hand over"
    )]
    fn theme_editor_change(&self, change: Change, last: bool) {
        {
            let mut view = self.editor.borrow_mut();
            let Some(draft) = view.draft.as_ref() else {
                return;
            };
            if draft.is_read_only() {
                return;
            }
            let before = draft.item().clone();
            let mut item = before.clone();
            if let Err(error) = change.apply(&mut item) {
                view.theme_editor.problem = self.text.text_with(
                    "theme-editor-problem-change",
                    &[("problem", &error.to_string())],
                );
                view.theme_editor.live = None;
                drop(view);
                self.show_editor(super::editor::Shown::Status);
                self.show_theme_editor();
                return;
            }
            view.theme_editor.problem.clear();
            view.loaded_issues = None;
            if !last {
                view.theme_editor.live = Some(item);
                let waiting = std::mem::replace(&mut view.theme_editor.canvas_soon, true);
                drop(view);
                if !waiting {
                    self.show_theme_editor_canvas_soon();
                }
                return;
            }
            view.theme_editor.live = None;
            if item.to_canonical_string() == before.to_canonical_string() {
                drop(view);
                self.show_theme_editor();
                return;
            }
            view.theme_editor.history.record(change.key(), before);
            if let Some(draft) = view.draft.as_mut() {
                draft.replace(item);
            }
        }
        self.show_editor(super::editor::Shown::Status);
        self.show_theme_editor();
    }

    /// Puts `group` of the theme open in the editor back as a new theme
    /// has it (`theme.reset_group`): for a text layer's group, the layer
    /// `layer`, or the one the page shows.
    pub(super) fn theme_editor_reset_group(&self, group: ThemeGroup, layer: Option<&str>) {
        if !self.theme_editor_open() {
            return;
        }
        let (content, shown) = {
            let view = self.editor.borrow();
            let Some(content) = view.draft.as_ref().and_then(|d| theme::content(d.item())) else {
                return;
            };
            let shown = view
                .theme_editor
                .text_layer
                .clone()
                .filter(|id| content.layer(id).is_some())
                .or_else(|| theme::main_layer(content));
            (content.clone(), shown)
        };
        let layer = layer.map(LayerId::from).or(shown);
        let Some(restore) = theme_groups::restore(&content, layer.as_ref(), group) else {
            return;
        };
        let change = match restore {
            theme_groups::Restore::Theme(changes) => Change::Theme(changes),
            theme_groups::Restore::Background(background) => Change::Background(background),
            theme_groups::Restore::Layer(changes) => {
                let Some(layer) = layer else {
                    return;
                };
                Change::Layer {
                    layer: layer.as_str().to_owned(),
                    changes,
                }
            }
        };
        self.theme_editor_change(Change::Restore(group, Box::new(change)), true);
    }

    /// Undoes (or redoes) the last change to the draft theme.
    pub(super) fn theme_editor_history(&self, redo: bool) {
        {
            let mut view = self.editor.borrow_mut();
            let Some(now) = view.draft.as_ref().map(|d| d.item().clone()) else {
                return;
            };
            if view.draft.as_ref().is_some_and(Draft::is_read_only) {
                return;
            }
            let history = &mut view.theme_editor.history;
            let back = if redo {
                history.redo(now)
            } else {
                history.undo(now)
            };
            let Some(back) = back else {
                return;
            };
            view.theme_editor.live = None;
            view.theme_editor.problem.clear();
            view.loaded_issues = None;
            if let Some(draft) = view.draft.as_mut() {
                draft.replace(back);
            }
        }
        self.show_editor(super::editor::Shown::Status);
        self.show_theme_editor();
    }

    /// Whether the editor shows a theme, so Undo and Redo act on it.
    pub(super) fn theme_editor_open(&self) -> bool {
        self.editor
            .borrow()
            .draft
            .as_ref()
            .is_some_and(|d| d.item().kind() == opal_model::Kind::Theme)
    }

    fn theme_editor_kind(&self, kind: i32) {
        let Some(now) = self.background() else {
            return;
        };
        let kind = match kind {
            1 => BackgroundKind::Gradient,
            2 => BackgroundKind::Picture,
            3 => BackgroundKind::Video,
            4 => BackgroundKind::Feed,
            5 => BackgroundKind::Transparent,
            _ => BackgroundKind::Colour,
        };
        if kind == now.kind {
            return;
        }
        if kind == BackgroundKind::Feed {
            // A live feed is chosen from the library's live feeds first.
            self.theme_editor_choose_feed();
            return;
        }
        if matches!(kind, BackgroundKind::Picture | BackgroundKind::Video) {
            // A picture or a video needs its file first.
            self.theme_editor_choose_media(kind == BackgroundKind::Video);
            return;
        }
        self.theme_editor_change(Change::Background(Box::new(Background::new(kind))), true);
    }

    fn theme_editor_bg_colour(&self, hex: &str, alpha: f32) {
        let (Some(now), Some(hex)) = (self.background(), picked(hex, alpha)) else {
            self.theme_editor_problem("theme-editor-problem-colour");
            return;
        };
        let kind = if now.kind == BackgroundKind::Transparent {
            BackgroundKind::Colour
        } else {
            now.kind
        };
        let mut wanted = Background::new(kind);
        wanted.colour = Some(hex);
        self.theme_editor_change(Change::Background(Box::new(wanted)), true);
    }

    fn theme_editor_gradient(&self, last: bool, f: impl FnOnce(&mut Gradient)) {
        let Some(now) = self.background() else {
            return;
        };
        let mut gradient = now
            .gradient
            .unwrap_or_else(|| edit::starting_gradient(now.colour.as_deref().unwrap_or("#24426B")));
        f(&mut gradient);
        let mut wanted = Background::new(BackgroundKind::Gradient);
        wanted.gradient = Some(gradient);
        self.theme_editor_change(Change::Background(Box::new(wanted)), last);
    }

    /// Opens the media picker for a background picture or video.
    fn theme_editor_choose_media(&self, video: bool) {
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
            super::media_picker::Purpose::ThemeVideo
        } else {
            super::media_picker::Purpose::ThemePicture
        });
    }

    /// Opens the picker for a background live feed.
    fn theme_editor_choose_feed(&self) {
        if self
            .editor
            .borrow()
            .draft
            .as_ref()
            .is_none_or(crate::editing::draft::Draft::is_read_only)
        {
            return;
        }
        self.open_media_picker(super::media_picker::Purpose::ThemeFeed);
    }

    /// Makes the live feed chosen (a camera by name, `true`, or a stream's
    /// address) the background, keeping the fit and anchor it had.
    pub(super) fn theme_editor_feed_chosen(&self, (camera, name): &(bool, String)) {
        let now = self.background();
        let mut wanted = Background::new(BackgroundKind::Feed);
        if *camera {
            wanted.device = Some(name.clone());
        } else {
            wanted.url = Some(name.clone());
        }
        match now.filter(|b| {
            matches!(
                b.kind,
                BackgroundKind::Picture | BackgroundKind::Video | BackgroundKind::Feed
            )
        }) {
            Some(now) => {
                wanted.fit = now.fit.or(Some(MediaFit::Cover));
                wanted.focus = now.focus;
            }
            None => wanted.fit = Some(MediaFit::Cover),
        }
        self.theme_editor_change(Change::Background(Box::new(wanted)), true);
    }

    /// Makes the library's picture or video `asset` (named `title`) the
    /// background, keeping the fit and anchor it had.
    pub(super) fn theme_editor_media_chosen(
        &self,
        asset: opal_model::AssetRef,
        video: bool,
        title: &str,
    ) {
        self.editor
            .borrow_mut()
            .theme_editor
            .names
            .insert(asset.as_str().to_owned(), title.to_owned());
        let kind = if video {
            BackgroundKind::Video
        } else {
            BackgroundKind::Picture
        };
        let now = self.background();
        let mut wanted = Background::new(kind.clone());
        wanted.asset = Some(asset);
        wanted.asset_name = Some(title.to_owned()).filter(|t| !t.trim().is_empty());
        // Another picture keeps the fit and anchor; a first one fills.
        match now.filter(|b| matches!(b.kind, BackgroundKind::Picture | BackgroundKind::Video)) {
            Some(now) => {
                wanted.fit = now.fit.or(Some(MediaFit::Cover));
                wanted.focus = now.focus;
            }
            None => wanted.fit = Some(MediaFit::Cover),
        }
        self.theme_editor_change(Change::Background(Box::new(wanted)), true);
    }

    fn theme_editor_box(&self, [x, y, w, h]: [f64; 4], last: bool, resized: bool) {
        let Some((_, area, canvas)) = self.editor.borrow().theme_editor.geometry else {
            return;
        };
        let rect = Rect {
            x: x * canvas.width,
            y: y * canvas.height,
            width: w * canvas.width,
            height: h * canvas.height,
        };
        self.theme_editor_frame(rect, area, resized, last);
    }

    fn theme_editor_frame(&self, rect: Rect, area: Rect, resized: bool, last: bool) {
        let layer = self
            .theme_editor_target()
            .and_then(|(content, id)| content.layer(&id).cloned());
        self.theme_editor_layer(
            theme::frame_change(rect, area, resized, layer.as_ref()),
            last,
        );
    }

    /// The pointer went down at `point` on the canvas (`size` pixels on
    /// screen): what it holds of the box, as `BoxEditor` numbers it.
    fn theme_editor_press(&self, point: (f32, f32), size: (f32, f32)) -> i32 {
        let model = self.theme_editor_model();
        if !model.get_box_shown() || !model.get_box_movable() {
            return -1;
        }
        let shown = crate::PlacedBox {
            x: model.get_box_x(),
            y: model.get_box_y(),
            w: model.get_box_w(),
            h: model.get_box_h(),
        };
        let grab = super::boxes::grab_at(&shown, point, size);
        self.editor.borrow_mut().theme_editor.box_drag =
            (grab >= 0).then(|| (super::boxes::placed(&shown), size));
        grab
    }

    /// The box dragged by `delta` (fractions of the canvas) holding
    /// `grab`: snapped to the middle of its area, the middle of the slide
    /// and the safe area, shown at once, drawn live and kept when `last`.
    fn theme_editor_drag(
        &self,
        grab: i32,
        delta: (f64, f64),
        keys: opal_model::theme::placement::Keys,
        last: bool,
    ) {
        use opal_model::theme::placement::{Grab, Placed, Targets, snapped};
        let Some((start, (width, height))) = self.editor.borrow().theme_editor.box_drag else {
            return;
        };
        let Some(grab) = Grab::from_number(grab) else {
            return;
        };
        let model = self.theme_editor_model();
        let safe = Placed::new(
            f64::from(model.get_safe_x()),
            f64::from(model.get_safe_y()),
            f64::from(model.get_safe_w()),
            f64::from(model.get_safe_h()),
        );
        let mut targets = Targets::new(Some(safe), &[]);
        targets
            .x
            .push(f64::from(model.get_area_x()) + f64::from(model.get_area_w()) / 2.0);
        targets
            .y
            .push(f64::from(model.get_area_y()) + f64::from(model.get_area_h()) / 2.0);
        let reach = super::boxes::reach(super::boxes::SNAP_REACH, width, height);
        let (placed, guides) = snapped(start, grab, delta, keys, &targets, reach);
        let shown = super::boxes::shown(placed);
        model.set_box_x(shown.x);
        model.set_box_y(shown.y);
        model.set_box_w(shown.w);
        model.set_box_h(shown.h);
        model.set_guides_x(super::boxes::lines(&guides.x));
        model.set_guides_y(super::boxes::lines(&guides.y));
        model.set_box_readout(super::boxes::readout(&self.text, placed).into());
        if last {
            self.editor.borrow_mut().theme_editor.box_drag = None;
        }
        self.theme_editor_box(
            [placed.x, placed.y, placed.w, placed.h],
            last,
            grab != Grab::Move,
        );
    }

    /// An arrow key moved the box by (`dx`, `dy`), fractions of the canvas.
    fn theme_editor_nudge(&self, dx: f64, dy: f64) {
        use opal_model::theme::placement::{Grab, Keys, drag};
        let model = self.theme_editor_model();
        let shown = crate::PlacedBox {
            x: model.get_box_x(),
            y: model.get_box_y(),
            w: model.get_box_w(),
            h: model.get_box_h(),
        };
        let placed = drag(
            super::boxes::placed(&shown),
            Grab::Move,
            dx,
            dy,
            Keys::default(),
        );
        self.theme_editor_box([placed.x, placed.y, placed.w, placed.h], true, false);
    }

    fn theme_editor_position(&self, field: i32, value: f64) {
        let Some((rect, area, _)) = self.editor.borrow().theme_editor.geometry else {
            return;
        };
        let value = value.clamp(-50.0, 150.0) / 100.0;
        let mut rect = rect;
        match field {
            0 => rect.x = area.x + value * area.width,
            1 => rect.y = area.y + value * area.height,
            2 => rect.width = value.max(0.01) * area.width,
            _ => rect.height = value.max(0.01) * area.height,
        }
        self.theme_editor_frame(rect, area, field >= 2, true);
    }

    fn theme_editor_transition(&self, f: impl FnOnce(&mut Value, &TransitionType)) {
        let Some(item) = self.theme_editor_item() else {
            return;
        };
        let Some(content) = theme::content(&item) else {
            return;
        };
        let mut transition = content.transition.as_ref().map_or_else(
            || json!({"type": "fade", "duration": 0.5}),
            |t| serde_json::to_value(t).unwrap_or_default(),
        );
        let kind = TransitionType::from(transition["type"].as_str().unwrap_or("fade"));
        f(&mut transition, &kind);
        self.theme_editor_change(Change::Theme(json!({ "transition": transition })), true);
    }

    /// Plays the transition on the canvas, from the sample's first slide to
    /// its second, drawn as the outputs draw it.
    fn theme_editor_play(&self) {
        if let Some(item) = self.theme_editor_item() {
            self.theme_editor_play_item(&item);
        }
    }

    /// Resting on transition `index` of the gallery plays it on the
    /// canvas, at the theme's length, without choosing it; -1 shows the
    /// slide again.
    fn theme_editor_peek(&self, index: i32) {
        let kind = usize::try_from(index)
            .ok()
            .and_then(|i| theme::TRANSITIONS.get(i));
        let (Some(kind), Some(mut item)) = (kind, self.theme_editor_item()) else {
            self.theme_editor_model().set_frame(-1);
            return;
        };
        theme::change(&mut item, |content| {
            let seconds = content
                .transition
                .as_ref()
                .and_then(|t| t.duration)
                .filter(|s| *s > 0.0)
                .unwrap_or(0.5);
            let seconds = if *kind == TransitionType::Cut {
                0.0
            } else {
                seconds
            };
            content.transition = Some(opal_model::theme::Transition::new(kind.clone(), seconds));
        });
        self.theme_editor_play_item(&item);
    }

    fn theme_editor_play_item(&self, item: &Item) {
        let Some(sample) = preview::sample_while_editing(
            &self.text,
            item,
            false,
            &self
                .editor_window
                .global::<crate::EditorModel<'_>>()
                .get_ribbon_tab(),
        ) else {
            return;
        };
        let root = self.library_root();
        let ((w, h), safe, footer) = {
            let view = self.editor.borrow();
            (
                view.theme_editor.shape(),
                view.theme_editor.safe.unwrap_or(SafeArea::NONE),
                view.theme_editor.footer.clone(),
            )
        };
        // Smaller than the canvas, so the frames are ready at once.
        let size = size_for(w, h, 260_000.0);
        let (frames, duration) = self
            .editor
            .borrow_mut()
            .theme_editor
            .previewer
            .transition_frames(
                item,
                &sample,
                root.as_deref(),
                (safe, (!footer.is_empty()).then_some(footer.as_str())),
                size,
                FRAMES,
            );
        if frames.is_empty() {
            return;
        }
        let model = self.theme_editor_model();
        let each = duration.as_millis().max(1) / FRAMES as u128;
        model.set_frame_time(i64::try_from(each.max(16)).unwrap_or(40));
        model.set_frames(ModelRc::new(VecModel::from(frames)));
        model.set_frame(0);
    }

    /// Reads the main output's safe area, then shows the theme editor again.
    fn theme_editor_read_safe_area(&self) {
        self.editor.borrow_mut().theme_editor.safe = Some(SafeArea::NONE);
        let operator = self.rc();
        spawn(async move {
            let Ok(settings) = operator.core.ask(GetSettings {}).await else {
                return;
            };
            let safe = settings
                .outputs
                .get(&OutputId::main())
                .map_or(SafeArea::NONE, |output| SafeArea {
                    top: output.safe_area.top,
                    right: output.safe_area.right,
                    bottom: output.safe_area.bottom,
                    left: output.safe_area.left,
                });
            {
                let mut view = operator.editor.borrow_mut();
                view.theme_editor.safe = Some(safe);
                settings
                    .defaults
                    .song_footer
                    .trim()
                    .clone_into(&mut view.theme_editor.footer);
            }
            operator.show_theme_editor();
        });
    }

    fn library_root(&self) -> Option<std::path::PathBuf> {
        self.library
            .borrow()
            .info()
            .map(|info| std::path::PathBuf::from(info.root))
    }

    /// Draws the canvas for the latest live change once this batch of
    /// events (a drag's moves) is handled.
    fn show_theme_editor_canvas_soon(&self) {
        let weak = self.this.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(8), move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    let pending =
                        std::mem::take(&mut operator.editor.borrow_mut().theme_editor.canvas_soon);
                    if pending && operator.editor.borrow().theme_editor.live.is_some() {
                        operator.show_theme_editor_canvas();
                    }
                }
            });
        });
    }

    /// Draws the canvas alone, for a live change.
    fn show_theme_editor_canvas(&self) {
        self.show_theme_editor_parts(false);
    }

    /// Shows the theme editor: the pictures, and the inspector's values.
    pub(super) fn show_theme_editor(&self) {
        self.show_theme_editor_parts(true);
    }

    #[allow(
        clippy::too_many_lines,
        reason = "fills the inspector, one value a line"
    )]
    fn show_theme_editor_parts(&self, everything: bool) {
        let Some(item) = self.theme_editor_item() else {
            return;
        };
        if self.editor.borrow().theme_editor.safe.is_none() {
            self.theme_editor_read_safe_area();
        }
        let Some(content) = theme::content(&item).cloned() else {
            return;
        };
        let Some(sample) = preview::sample_while_editing(
            &self.text,
            &item,
            true,
            &self
                .editor_window
                .global::<crate::EditorModel<'_>>()
                .get_ribbon_tab(),
        ) else {
            return;
        };
        let model = self.theme_editor_model();
        let root = self.library_root();
        let (aspect, shapes, safe, footer) = {
            let mut view = self.editor.borrow_mut();
            let theme_editor = &mut view.theme_editor;
            if theme_editor
                .text_layer
                .as_ref()
                .is_none_or(|id| content.layer(id).is_none())
            {
                theme_editor.text_layer = theme::main_layer(&content);
            }
            (
                theme_editor.aspect.min(theme_editor.shapes().len() - 1),
                theme_editor.shapes(),
                theme_editor.safe.unwrap_or(SafeArea::NONE),
                theme_editor.footer.clone(),
            )
        };
        let target = self.editor.borrow().theme_editor.text_layer.clone();

        // The groups that differ from a new theme's, for their restore
        // buttons.
        let mut changed = String::from(",");
        for group in theme_groups::changed(&content, target.as_ref()) {
            changed.push_str(group.name());
            changed.push(',');
        }
        model.set_changed_groups(changed.into());

        // Its background video plays behind the pictures.
        self.play_editor_video(Some(&content));

        // The pictures: the chosen shape large, then every shape small.
        let (w, h) = shapes[aspect];
        let mut sizes = vec![size_for(w, h, 640_000.0)];
        if everything {
            sizes.extend(
                shapes
                    .iter()
                    .map(|&(w, h)| size_for(w, h, 112.0 * 112.0 * f64::from(w) / f64::from(h))),
            );
        }
        let views = self.editor.borrow_mut().theme_editor.previewer.theme_views(
            &item,
            &sample,
            root.as_deref(),
            (safe, (!footer.is_empty()).then_some(footer.as_str())),
            target.as_ref(),
            &sizes,
        );
        let Some(main) = views.first() else {
            return;
        };
        if let Some(image) = &main.image {
            model.set_canvas(image.clone());
        }
        self.follow_editor_video();
        model.set_canvas_aspect((f64::from(w) / f64::from(h)) as f32);
        model.set_canvas_warning(if main.below_min {
            self.text.text("theme-editor-text-too-small").into()
        } else {
            SharedString::new()
        });
        let canvas = main.canvas;
        let fraction = |v: f64, of: f64| (v / of) as f32;
        // Without a safe area of its own, the guide shows the broadcast
        // action-safe margin.
        let guide = if safe == SafeArea::NONE {
            SafeArea::ACTION.rect(canvas)
        } else {
            main.safe
        };
        model.set_safe_x(fraction(guide.x, canvas.width));
        model.set_safe_y(fraction(guide.y, canvas.height));
        model.set_safe_w(fraction(guide.width, canvas.width));
        model.set_safe_h(fraction(guide.height, canvas.height));
        if !everything {
            return;
        }
        model.set_thumbs(ModelRc::new(VecModel::from(
            views
                .iter()
                .skip(1)
                .zip(&shapes)
                .map(|(view, &(w, h))| ThemeThumb {
                    image: view.image.clone().unwrap_or_default(),
                    label: theme::shape_label((w, h)).into(),
                    aspect: w as f32 / h as f32,
                    warning: view.below_min,
                })
                .collect::<Vec<_>>(),
        )));
        model.set_aspect(index(aspect));

        let (can_undo, can_redo) = self.editor.borrow().theme_editor.history.can();
        model.set_can_undo(can_undo);
        model.set_can_redo(can_redo);
        model.set_read_only(
            self.editor
                .borrow()
                .draft
                .as_ref()
                .is_some_and(crate::editing::draft::Draft::is_read_only),
        );

        // The box of the layer being changed.
        model.set_box_shown(main.layer.is_some());
        if let Some(rect) = main.layer {
            model.set_box_x(fraction(rect.x, canvas.width));
            model.set_box_y(fraction(rect.y, canvas.height));
            model.set_box_w(fraction(rect.width, canvas.width));
            model.set_box_h(fraction(rect.height, canvas.height));
        }
        model.set_box_movable(
            target
                .as_ref()
                .is_some_and(|id| theme::is_top_level(&content, id)),
        );
        model.set_area_x(fraction(main.area.x, canvas.width));
        model.set_area_y(fraction(main.area.y, canvas.height));
        model.set_area_w(fraction(main.area.width, canvas.width));
        model.set_area_h(fraction(main.area.height, canvas.height));

        self.show_theme_editor_background(&content, root.as_deref());
        self.show_theme_editor_text(&content, main, target.as_ref());
        self.show_theme_editor_looks(&content);
        self.show_theme_editor_transition(&content);
        self.show_theme_editor_effects(&content);
        // The Insert tab's kinds this theme already has one of.
        let taken = |key: &str| {
            theme::Insert::from_key(key).is_some_and(|insert| !insert.allowed_in(&content))
        };
        let texts: Vec<bool> = [
            "title",
            "secondary",
            "slide-number",
            "custom",
            "clock",
            "next",
            "reference",
            "footnotes",
        ]
        .into_iter()
        .map(taken)
        .collect();
        model.set_inserts_taken(ModelRc::new(VecModel::from(texts)));
        model.set_logo_taken(taken("logo"));
        let mut view = self.editor.borrow_mut();
        view.theme_editor.geometry = main.layer.map(|rect| (rect, main.area, canvas));
    }

    /// The Bible and Song tabs: whether each shows, and how each part
    /// looks (unset values as the body text's).
    fn show_theme_editor_looks(&self, content: &opal_model::theme::ThemeContent) {
        use opal_model::theme::ThemeUse;
        let model = self.theme_editor_model();
        model.set_bible_parts(matches!(content.use_for, ThemeUse::All | ThemeUse::Bible));
        model.set_song_parts(matches!(
            content.use_for,
            ThemeUse::All | ThemeUse::Songs | ThemeUse::SongsAndPresentations
        ));
        let (fonts, look) = {
            let view = self.editor.borrow();
            (
                view.theme_editor.fonts.clone(),
                view.theme_editor.look.clone(),
            )
        };
        let body_font = content
            .format
            .as_ref()
            .and_then(|f| f.font.clone())
            .or_else(|| look.as_ref().map(|l| l.font.clone()))
            .unwrap_or_default();
        let body_size = look.as_ref().map_or(60.0, |l| l.size);
        let body_colour = look
            .as_ref()
            .map_or_else(|| "#FFFFFF".to_owned(), |l| l.colour.clone());
        let weights = look
            .as_ref()
            .map_or_else(Vec::new, |l| opal_render::fonts::family_weights(&l.font));
        #[allow(clippy::cast_possible_truncation, reason = "points and indices")]
        let state = |part: Option<&opal_model::theme::PartLook>, shown: bool| {
            let part = part.cloned().unwrap_or_default();
            let weight = part.weight.unwrap_or(400.0);
            let font = part.font.clone().unwrap_or_else(|| body_font.clone());
            crate::ThemePart {
                show: shown,
                hex: part
                    .color
                    .as_deref()
                    .and_then(|c| content.colour(c))
                    .map_or_else(|| body_colour.clone(), |c| opaque_hex(&c.to_string()))
                    .into(),
                weight_index: index(
                    weights
                        .iter()
                        .position(|w| (*w - weight).abs() < 1.0)
                        .unwrap_or(0),
                ),
                italic: part.italic.unwrap_or(false),
                size: part.size.as_ref().map_or(body_size, |s| {
                    s.resolve(1080.0, opal_model::theme::Size::new(1920.0, 1080.0))
                }) as f32,
                font_index: index(
                    fonts
                        .iter()
                        .position(|f| f.eq_ignore_ascii_case(&font))
                        .unwrap_or(0),
                ),
                caps_index: match part.caps {
                    Some(opal_model::text::Caps::All) => 1,
                    Some(opal_model::text::Caps::Small) => 2,
                    _ => 0,
                },
                rule: part.rule != Some(false),
                continued: part
                    .continued
                    .clone()
                    .unwrap_or_else(|| opal_model::theme::passage::DEFAULT_CONTINUED.to_owned())
                    .into(),
            }
        };
        let bible = content.bible.clone().unwrap_or_default();
        let song = content.song.clone().unwrap_or_default();
        model.set_words_of_jesus(state(
            bible.words_of_jesus.as_ref(),
            bible.shows_words_of_jesus(),
        ));
        model.set_headings(state(bible.headings.as_ref(), bible.shows_headings()));
        model.set_footnotes(state(bible.footnotes.as_ref(), bible.shows_footnotes()));
        model.set_section_label(state(song.section_label.as_ref(), song.shows_labels()));
        self.show_theme_colours(content);
    }

    /// The theme's six named colours, for every picker's first row.
    fn show_theme_colours(&self, content: &opal_model::theme::ThemeContent) {
        use opal_model::theme::PaletteKey;
        use slint::Model as _;
        let model = self.theme_editor_model();
        let palette = content.palette_or_empty();
        let swatches: Vec<crate::NamedSwatch> = PaletteKey::ALL
            .iter()
            .map(|key| crate::NamedSwatch {
                name: self
                    .text
                    .text(&format!("theme-colour-{}", key.as_str()))
                    .into(),
                hex: opaque_hex(palette.hex(key)).into(),
            })
            .collect();
        // A theme without a palette offers none.
        let (swatches, keys) = if content.palette.is_some() {
            (
                swatches,
                PaletteKey::ALL
                    .iter()
                    .map(|key| key.as_str().to_owned())
                    .collect(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        // Changed in place where it can be: a new list would make the
        // palette's rows again, and with them the picker whose flyout a
        // colour is being dragged in.
        let shown = model.get_theme_colours();
        if shown.row_count() == swatches.len() {
            for (row, swatch) in swatches.into_iter().enumerate() {
                if shown.row_data(row).as_ref() != Some(&swatch) {
                    shown.set_row_data(row, swatch);
                }
            }
        } else {
            model.set_theme_colours(ModelRc::new(VecModel::from(swatches)));
        }
        model.set_theme_colour_keys(strings(keys));
        let palettes: Vec<crate::ThemePalette> = theme_palettes(&self.text)
            .into_iter()
            .map(|(name, palette)| crate::ThemePalette {
                name: name.into(),
                colours: ModelRc::new(VecModel::from(
                    PaletteKey::ALL
                        .iter()
                        .map(|key| colour(palette.hex(key)))
                        .collect::<Vec<_>>(),
                )),
            })
            .collect();
        model.set_palettes(ModelRc::new(VecModel::from(palettes)));
    }

    fn show_theme_editor_background(
        &self,
        content: &opal_model::theme::ThemeContent,
        root: Option<&std::path::Path>,
    ) {
        let model = self.theme_editor_model();
        let background = edit::background(content);
        model.set_kind(match background.kind {
            BackgroundKind::Gradient => 1,
            BackgroundKind::Picture => 2,
            BackgroundKind::Video => 3,
            BackgroundKind::Feed => 4,
            BackgroundKind::Transparent => 5,
            _ => 0,
        });
        let canvas = background
            .colour
            .clone()
            .unwrap_or_else(|| "#000000".to_owned());
        model.set_bg_colour(colour(&canvas));
        model.set_bg_hex(opaque_hex(&canvas).into());
        model.set_bg_alpha(theme::alpha_of(&canvas) as f32);
        let gradient = background.gradient.clone();
        model.set_gradient_type(i32::from(
            gradient
                .as_ref()
                .is_some_and(|g| g.gradient_type == GradientType::Radial),
        ));
        model.set_gradient_angle(gradient.as_ref().and_then(|g| g.angle).unwrap_or(180.0) as f32);
        let centre = gradient.as_ref().and_then(|g| g.centre.as_ref());
        model.set_gradient_centre_x(centre.and_then(|c| c.x).unwrap_or(0.5) as f32);
        model.set_gradient_centre_y(centre.and_then(|c| c.y).unwrap_or(0.5) as f32);
        model.set_stops(ModelRc::new(VecModel::from(
            gradient
                .as_ref()
                .map_or_else(Vec::new, |g| g.stops.clone())
                .iter()
                .map(|stop: &GradientStop| ThemeStop {
                    colour: colour(&stop.color),
                    hex: opaque_hex(&stop.color).into(),
                    alpha: theme::alpha_of(&stop.color) as f32,
                    at: stop.at as f32,
                })
                .collect::<Vec<_>>(),
        )));
        let animation = gradient.as_ref().and_then(|g| g.animation.as_ref());
        model.set_gradient_animated(animation.is_some());
        model.set_gradient_motion(animation.map_or(0, |a| gradient_motion_index(&a.effect)));
        model.set_gradient_duration(
            animation.map_or(DEFAULT_GRADIENT_DURATION, GradientAnimation::seconds) as f32,
        );
        let asset = background.asset.clone();
        let path = asset
            .as_ref()
            .zip(root)
            .and_then(|(asset, root)| opal_render::FolderAssets::new(root).path(asset));
        // The name it was chosen by, else the file's type.
        let title = asset.as_ref().and_then(|asset| {
            background.asset_name.clone().or_else(|| {
                self.editor
                    .borrow()
                    .theme_editor
                    .names
                    .get(asset.as_str())
                    .cloned()
            })
        });
        let name = asset.as_ref().map_or_else(String::new, |_| {
            title.as_deref().map_or_else(
                || {
                    let kind = path
                        .as_ref()
                        .and_then(|p| p.extension())
                        .map_or_else(String::new, |e| e.to_string_lossy().to_uppercase());
                    self.text
                        .text_with("theme-editor-media-file", &[("type", &kind)])
                },
                super::video_controls::shown_name,
            )
        });
        let feed = super::video_controls::feed_name(&background);
        let name = feed.clone().unwrap_or(name);
        model.set_media_name(name.into());
        model.set_media_title(feed.or(title).unwrap_or_default().into());
        let picture = (background.kind == BackgroundKind::Picture)
            .then_some(path.as_ref())
            .flatten()
            .and_then(|p| slint::Image::load_from_path(p).ok());
        model.set_media_image(picture.unwrap_or_default());
        model.set_fit(index(
            background
                .fit
                .as_ref()
                .and_then(|fit| FITS.iter().position(|f| f == fit))
                .unwrap_or(0),
        ));
        let focus = background.focus.as_ref();
        model.set_focus_x(focus.and_then(|f| f.x).unwrap_or(0.5) as f32);
        model.set_focus_y(focus.and_then(|f| f.y).unwrap_or(0.5) as f32);
        let time = |t: Option<f64>| t.map_or_else(String::new, super::media_details::time_text);
        model.set_video_start(time(background.start).into());
        model.set_video_end(time(background.end).into());
    }

    #[allow(
        clippy::too_many_lines,
        reason = "fills the inspector, one value a line"
    )]
    fn show_theme_editor_text(
        &self,
        content: &opal_model::theme::ThemeContent,
        main: &preview::ThemeView,
        target: Option<&LayerId>,
    ) {
        let model = self.theme_editor_model();
        let areas = theme::areas(content);
        model.set_areas(strings(areas.iter().map(|area| self.area_name(area))));
        let chosen = target.and_then(|id| areas.iter().find(|a| &a.id == id));
        model.set_area(index(
            chosen
                .and_then(|c| areas.iter().position(|a| a.id == c.id))
                .unwrap_or(0),
        ));
        model.set_area_kind(
            chosen
                .map_or("words", |area| match &area.placeholder {
                    _ if area.picture => "picture",
                    Some(opal_model::theme::Placeholder::Lyrics) | None => "words",
                    Some(opal_model::theme::Placeholder::Copyright) => "footer",
                    Some(other) => other.as_str(),
                })
                .into(),
        );
        model.set_area_removable(chosen.is_some_and(|area| area.removable(content)));
        model.set_area_text(
            target
                .and_then(|id| content.layer(id))
                .and_then(|layer| layer.props.text.clone())
                .unwrap_or_default()
                .into(),
        );
        let footer = theme::footer_layer(content).and_then(|id| content.layer(&id));
        model.set_has_footer(footer.is_some());
        model.set_footer_shown(footer.is_some_and(|layer| layer.props.hidden != Some(true)));

        if chosen.is_some_and(|area| area.picture) {
            model.set_has_text(false);
            self.editor.borrow_mut().theme_editor.look = None;
            return;
        }
        let Some(resolved) = main.resolved.as_ref() else {
            model.set_has_text(false);
            self.editor.borrow_mut().theme_editor.look = None;
            return;
        };
        model.set_has_text(true);
        let look = theme::text_look(resolved, main.canvas);
        let (mut text, fonts) = self.text_model(content, &look);
        let position = main
            .layer
            .map_or([0.0; 4], |rect| theme::box_percent(rect, main.area));
        text.safe = resolved
            .props
            .frame
            .as_ref()
            .and_then(|f| f.area.as_ref())
            .is_some_and(|a| *a == opal_model::theme::Area::Safe);
        text.x = position[0] as f32;
        text.y = position[1] as f32;
        text.w = position[2] as f32;
        text.h = position[3] as f32;
        model.set_fonts(strings(fonts.iter().cloned()));
        model.set_text(text);
        let mut view = self.editor.borrow_mut();
        view.theme_editor.fonts = fonts;
        view.theme_editor.look = Some(look);
    }

    /// What the Typography controls show for a text layer that looks like
    /// `look` in a theme with `content`, and the fonts offered (its own
    /// first). Its box is left for the caller.
    #[allow(clippy::cast_possible_truncation, reason = "sizes and percentages")]
    pub(super) fn text_model(
        &self,
        content: &opal_model::theme::ThemeContent,
        look: &TextLook,
    ) -> (ThemeText, Vec<String>) {
        // The fonts: the theme's own, Opal's, then this computer's.
        let fonts = self.theme_editor_fonts(content, &look.font);
        // The weights the font has, each named and drawn at its weight.
        let weights = opal_render::fonts::family_weights(&look.font);
        let editor_model = self.editor_window.global::<ThemeEditorModel<'_>>();
        editor_model.set_weights(strings(weights.iter().map(|w| {
            self.text
                .text(&format!("theme-editor-weight-{}", theme::weight_name(*w)))
        })));
        #[allow(clippy::cast_possible_truncation, reason = "100 to 900")]
        editor_model.set_weight_values(ModelRc::new(VecModel::from(
            weights.iter().map(|w| *w as i32).collect::<Vec<_>>(),
        )));
        editor_model.set_weight_family(look.font.as_str().into());
        let font_index = fonts
            .iter()
            .position(|f| f.eq_ignore_ascii_case(&look.font))
            .unwrap_or(0);
        let embedded = content
            .font(&look.font)
            .is_some_and(|f| !f.faces.is_empty());
        let bundled = opal_render::BUNDLED
            .iter()
            .any(|f| f.family.eq_ignore_ascii_case(&look.font));
        let installed = self
            .editor
            .borrow()
            .theme_editor
            .installed
            .as_ref()
            .is_some_and(|all| all.iter().any(|f| f.eq_ignore_ascii_case(&look.font)));
        // Only a font this computer can't show is worth a word; one that
        // is installed here but not kept in the theme shows nothing.
        let note = if embedded || bundled || installed {
            String::new()
        } else {
            self.text.text("theme-editor-font-missing")
        };
        let text = ThemeText {
            font_index: index(font_index),
            font_note: note.into(),
            size: look.size as f32,
            colour: colour(&look.colour),
            hex: opaque_hex(&look.colour).into(),
            alpha: theme::alpha_of(&look.colour) as f32,
            weight_index: index(theme::weight_index(&weights, look.weight)),
            italic: look.italic,
            caps_index: match look.caps {
                opal_model::text::Caps::All => 1,
                opal_model::text::Caps::Small => 2,
                _ => 0,
            },
            lines_index: index(look.lines),
            position_index: match look.position {
                opal_model::text::TextPosition::Super => 1,
                opal_model::text::TextPosition::Sub => 2,
                _ => 0,
            },
            line_height: look.line_height as f32,
            letter_spacing: look.letter_spacing as f32,
            align_index: match look.align {
                opal_model::theme::Align::Start => 0,
                opal_model::theme::Align::End => 2,
                opal_model::theme::Align::Justify => 3,
                _ => 1,
            },
            valign_index: match look.valign {
                opal_model::theme::VerticalAlign::Start => 0,
                opal_model::theme::VerticalAlign::End => 2,
                _ => 1,
            },
            outline: look.outline,
            outline_width: look.outline_width as f32,
            outline_colour: colour(&look.outline_colour),
            outline_hex: opaque_hex(&look.outline_colour).into(),
            outline_alpha: theme::alpha_of(&look.outline_colour) as f32,
            shadow: look.shadow,
            shadow_colour: colour(&look.shadow_colour),
            shadow_hex: opaque_hex(&look.shadow_colour).into(),
            shadow_alpha: theme::alpha_of(&look.shadow_colour) as f32,
            shadow_x: look.shadow_x as f32,
            shadow_y: look.shadow_y as f32,
            shadow_blur: look.shadow_blur as f32,
            fit_index: match look.fit {
                opal_model::theme::FitMode::Fixed => 0,
                opal_model::theme::FitMode::Fill => 2,
                _ => 1,
            },
            fit_min: look.fit_min as f32,
            has_max: look.fit_max.is_some(),
            fit_max: look.fit_max.unwrap_or(look.size * 1.5) as f32,
            consistent: look.consistent,
            safe: false,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
        (text, fonts)
    }

    /// The fonts offered: the theme's own, Opal's, then every family on
    /// this computer; `current` is always among them.
    fn theme_editor_fonts(
        &self,
        content: &opal_model::theme::ThemeContent,
        current: &str,
    ) -> Vec<String> {
        if self.editor.borrow().theme_editor.installed.is_none() {
            let installed = opal_render::fonts::installed_families();
            self.editor.borrow_mut().theme_editor.installed = Some(installed);
        }
        let view = self.editor.borrow();
        let mut fonts: Vec<String> = Vec::new();
        let mut add = |name: &str| {
            if !fonts.iter().any(|f| f.eq_ignore_ascii_case(name)) {
                fonts.push(name.to_owned());
            }
        };
        add(current);
        for family in &content.fonts {
            add(&family.family);
        }
        for font in opal_render::BUNDLED {
            add(font.family);
        }
        for family in view.theme_editor.installed.iter().flatten() {
            add(family);
        }
        // The current font first, then the rest in order.
        let first = fonts.remove(0);
        fonts.sort_by_key(|f| f.to_lowercase());
        let at = fonts
            .binary_search_by_key(&first.to_lowercase(), |f| f.to_lowercase())
            .unwrap_or_else(|i| i);
        fonts.insert(at, first);
        fonts
    }

    fn show_theme_editor_transition(&self, content: &opal_model::theme::ThemeContent) {
        let model = self.theme_editor_model();
        let transition = content.transition.as_ref();
        let kind = transition.map_or(TransitionType::Fade, |t| t.transition_type.clone());
        model.set_transition(index(
            theme::TRANSITIONS
                .iter()
                .position(|k| *k == kind)
                .unwrap_or(0),
        ));
        model.set_seconds(transition.and_then(|t| t.duration).unwrap_or(0.5) as f32);
        let typed = self.editor.borrow().theme_editor.transition_search.clone();
        let items: Vec<crate::GalleryItem> = theme::TRANSITIONS
            .iter()
            .map(|k| crate::GalleryItem {
                name: self.text.text(&format!("transition-{}", k.as_str())).into(),
                drawing: super::ribbon::transition_drawing(Some(k)).into(),
                selected: *k == kind,
                group: index(theme::transition_group(k)),
                ..crate::GalleryItem::default()
            })
            .collect();
        let (items, shown) = super::ribbon::searched_in_groups(items, &typed);
        model.set_transition_items(ModelRc::new(VecModel::from(items)));
        model.set_transition_shown(shown);
        // The directions always show, so nothing moves; a zoom shows its
        // two ways in their place.
        let directions = theme::directions(&kind);
        let shown: &[&str] = if directions.is_empty() {
            &theme::DIRECTIONS
        } else {
            directions
        };
        model.set_directions(strings(
            shown
                .iter()
                .map(|d| self.text.text(&format!("theme-editor-direction-{d}"))),
        ));
        model.set_animate_footer(transition.is_some_and(|t| t.animate_footer));
        model.set_has_direction(!directions.is_empty());
        let direction = transition
            .and_then(|t| t.direction.as_ref())
            .map(|d| d.as_str().to_owned());
        model.set_direction(index(
            direction
                .and_then(|d| directions.iter().position(|x| *x == d))
                .unwrap_or(0),
        ));
    }
}

impl Operator {
    /// An area's name as the ribbon shows it.
    fn area_name(&self, area: &theme::SlideArea) -> String {
        match &area.placeholder {
            Some(opal_model::theme::Placeholder::Copyright) => {
                self.text.text("theme-editor-footer")
            }
            Some(placeholder) if placeholder.is_known() && !area.picture => self.text.text(
                &format!("theme-editor-placeholder-{}", placeholder.as_str()),
            ),
            _ => area.name.clone(),
        }
    }

    /// Adds the area `key` names (`title`, `clock`, `logo`…): a text
    /// layer at once, or a picture once one is chosen.
    fn theme_editor_insert(&self, key: &str) {
        let Some(insert) = theme::Insert::from_key(key) else {
            return;
        };
        if self
            .editor
            .borrow()
            .draft
            .as_ref()
            .is_none_or(Draft::is_read_only)
        {
            return;
        }
        let allowed = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .and_then(|d| theme::content(d.item()))
            .is_some_and(|content| insert.allowed_in(content));
        if !allowed {
            return;
        }
        match insert {
            theme::Insert::Text(ref placeholder) => {
                let name = self.text.text(&format!(
                    "theme-editor-placeholder-{}",
                    placeholder.as_str()
                ));
                let words = self.text.text("theme-ribbon-fixed-words-start");
                self.theme_editor_add(&insert, &name, None, &words);
            }
            theme::Insert::Logo => {
                self.open_media_picker(super::media_picker::Purpose::ThemeArea { logo: true });
            }
            theme::Insert::Picture => {
                self.open_media_picker(super::media_picker::Purpose::ThemeArea { logo: false });
            }
        }
    }

    /// Adds a logo or picture showing `asset` (named `title`), chosen in
    /// the media picker.
    pub(super) fn theme_editor_picture_area(
        &self,
        asset: &opal_model::AssetRef,
        title: &str,
        logo: bool,
    ) {
        self.editor
            .borrow_mut()
            .theme_editor
            .names
            .insert(asset.as_str().to_owned(), title.to_owned());
        let insert = if logo {
            theme::Insert::Logo
        } else {
            theme::Insert::Picture
        };
        let name = if title.trim().is_empty() {
            self.text.text(if logo {
                "theme-ribbon-logo"
            } else {
                "theme-ribbon-picture"
            })
        } else {
            title.to_owned()
        };
        self.theme_editor_add(&insert, &name, Some(asset.as_str()), "");
    }

    /// Adds the layer for `insert` and chooses it, so the ribbon changes it
    /// next.
    fn theme_editor_add(
        &self,
        insert: &theme::Insert,
        name: &str,
        asset: Option<&str>,
        words: &str,
    ) {
        let Some(content) = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .and_then(|d| theme::content(d.item()).cloned())
        else {
            return;
        };
        // One of each kind, except Fixed words and pictures.
        if !insert.allowed_in(&content) {
            return;
        }
        let id = edit::free_layer_id(&content, insert.base_id());
        let mut layer = insert.layer(&id, name, asset, words);
        self.editor.borrow_mut().theme_editor.text_layer = Some(id);
        // A Reference or Footnotes area makes room in the body text's.
        let change = match theme::room_for(insert, &content) {
            Some((frame, body, room)) => {
                if let Ok(frame) = serde_json::from_value(frame) {
                    layer.props.frame = Some(frame);
                }
                Change::Batch(vec![
                    Change::Add(Box::new(layer)),
                    Change::Layer {
                        layer: body.as_str().to_owned(),
                        changes: room,
                    },
                ])
            }
            None => Change::Add(Box::new(layer)),
        };
        self.theme_editor_change(change, true);
    }

    /// Takes the chosen area away, and goes back to the words.
    fn theme_editor_remove_area(&self) {
        let Some((content, id)) = self.theme_editor_target() else {
            return;
        };
        let removable = theme::areas(&content)
            .iter()
            .any(|area| area.id == id && area.removable(&content));
        if !removable {
            return;
        }
        self.editor.borrow_mut().theme_editor.text_layer = None;
        self.theme_editor_change(Change::Remove(id), true);
    }

    /// Shows or hides the footer on every slide.
    fn theme_editor_footer(&self, on: bool) {
        let Some(content) = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .and_then(|d| theme::content(d.item()).cloned())
        else {
            return;
        };
        let Some(id) = theme::footer_layer(&content) else {
            // A theme without a footer gets one, in its usual place.
            if on {
                let id = edit::free_layer_id(&content, "copyright");
                let name = self.text.text("theme-editor-footer");
                let layer = theme::new_footer(&id, &name);
                self.theme_editor_change(Change::Add(Box::new(layer)), true);
            }
            return;
        };
        self.theme_editor_change(
            Change::Layer {
                layer: id.as_str().to_owned(),
                changes: json!({"hidden": if on { Value::Null } else { json!(true) }}),
            },
            true,
        );
    }

    /// The background's effects, for the Design tab.
    fn show_theme_editor_effects(&self, content: &opal_model::theme::ThemeContent) {
        let model = self.theme_editor_model();
        let layer = backdrop(content);
        model.set_has_backdrop(layer.is_some());
        let filters = backdrop_filters(layer);
        let value = |key: &str, neutral: f64| {
            super::slide_props::effect_value(&filters, key, neutral) as f32
        };
        model.set_effects(crate::ThemeEffects {
            blur: value("blur", 0.0),
            brightness: value("brightness", 100.0),
            contrast: value("contrast", 100.0),
            saturation: value("saturation", 100.0),
            greyscale: value("greyscale", 0.0),
            noise: value("noise", 0.0),
        });
    }

    /// Sets the background's effect `key` to `value` (a percentage), or
    /// takes it off at its neutral value.
    fn theme_editor_effect(&self, key: &str, value: f64, last: bool) {
        let Some(content) = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .and_then(|d| theme::content(d.item()).cloned())
        else {
            return;
        };
        let Some(layer) = backdrop(&content) else {
            return;
        };
        let filters = super::slide_props::effects_with(backdrop_filters(Some(layer)), key, value);
        self.theme_editor_change(
            Change::Layer {
                layer: layer.id.as_str().to_owned(),
                changes: json!({"filters": if filters.is_empty() { Value::Null } else { Value::Array(filters) }}),
            },
            last,
        );
    }
}

/// The layer under everything that shows a gradient, picture or video,
/// which the effects change.
fn backdrop(content: &opal_model::theme::ThemeContent) -> Option<&opal_model::theme::Layer> {
    edit::background_layer(content).and_then(|i| content.layers.get(i))
}

fn backdrop_filters(layer: Option<&opal_model::theme::Layer>) -> Vec<Value> {
    layer
        .and_then(|l| l.props.filters.as_ref())
        .and_then(|f| serde_json::to_value(f).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

impl ThemeEditorView {
    /// Every shape in the strip: 16:9, then those added on this computer.
    pub(super) fn shapes(&self) -> Vec<(u32, u32)> {
        std::iter::once(theme::MAIN_SHAPE)
            .chain(self.extra_shapes.iter().copied())
            .collect()
    }

    /// The shape shown large.
    fn shape(&self) -> (u32, u32) {
        let shapes = self.shapes();
        shapes[self.aspect.min(shapes.len() - 1)]
    }
}

/// The ready-made palettes Design › Colours offers: Default, then the
/// starter themes' own (each pair once).
fn theme_palettes(text: &opal_i18n::Localiser) -> Vec<(String, opal_model::theme::Palette)> {
    let mut palettes = vec![(
        text.text("theme-palette-default"),
        opal_model::theme::Palette::default_palette(),
    )];
    for item in opal_model::theme::starters() {
        if let opal_model::Body::Theme { content, .. } = &item.body
            && let Some(palette) = &content.palette
            && !palettes.iter().any(|(_, known)| known == palette)
        {
            palettes.push((item.title.clone(), palette.clone()));
        }
    }
    palettes
}

/// A colour picked in a well: `alpha` below 0 keeps the opacity typed.
pub(super) fn picked(hex: &str, alpha: f32) -> Option<String> {
    // One of the theme's named colours stays linked to it.
    if let Some(key) = opal_model::theme::PaletteKey::named(hex.trim()) {
        return Some(key.as_str().to_owned());
    }
    let alpha = if alpha < 0.0 {
        let digits = hex.trim().trim_start_matches('#');
        if digits.len() == 8 {
            u8::from_str_radix(&digits[6..], 16).map_or(1.0, |a| f64::from(a) / 255.0)
        } else {
            1.0
        }
    } else {
        f64::from(alpha)
    };
    theme::colour_with_alpha(hex, alpha)
}

/// Only the kind of `background`, so a change keeps the rest as it is.
fn only_kind(background: Background) -> Background {
    Background {
        fit: background.fit,
        focus: background.focus,
        ..Background::new(background.kind)
    }
}

/// Index of `motion` in the gradient motion segmented control.
pub(super) fn gradient_motion_index(motion: &GradientMotion) -> i32 {
    match motion {
        GradientMotion::Flow => 1,
        GradientMotion::Swirl => 2,
        GradientMotion::Pulse => 3,
        GradientMotion::Wave | GradientMotion::Unknown(_) => 0,
    }
}

/// Motion effect for index `i` in the gradient motion segmented control.
fn gradient_motion_from_index(i: i32) -> GradientMotion {
    match i {
        1 => GradientMotion::Flow,
        2 => GradientMotion::Swirl,
        3 => GradientMotion::Pulse,
        _ => GradientMotion::Wave,
    }
}

/// Turns gradient animation on (with the default wave effect and duration) or
/// off.
pub(super) fn toggle_gradient_animation(gradient: &mut Gradient, on: bool) {
    if on {
        gradient.animation.get_or_insert_with(|| GradientAnimation {
            effect: GradientMotion::Wave,
            duration: Some(DEFAULT_GRADIENT_DURATION),
            extra: opal_model::Extra::new(),
        });
    } else {
        gradient.animation = None;
    }
}

/// Sets the gradient animation's motion effect.
pub(super) fn set_gradient_motion(gradient: &mut Gradient, index: i32) {
    let effect = gradient_motion_from_index(index);
    match &mut gradient.animation {
        Some(animation) => animation.effect = effect,
        None => {
            gradient.animation = Some(GradientAnimation {
                effect,
                duration: Some(DEFAULT_GRADIENT_DURATION),
                extra: opal_model::Extra::new(),
            });
        }
    }
}

/// Sets the gradient animation's cycle duration in seconds.
pub(super) fn set_gradient_duration(gradient: &mut Gradient, seconds: f32) {
    let duration = theme::round(f64::from(seconds).clamp(2.0, 60.0), 1);
    match &mut gradient.animation {
        Some(animation) => animation.duration = Some(duration),
        None => {
            gradient.animation = Some(GradientAnimation {
                effect: GradientMotion::Wave,
                duration: Some(duration),
                extra: opal_model::Extra::new(),
            });
        }
    }
}

/// Adds a colour in the middle of the widest gap between two colours.
pub(super) fn add_stop(gradient: &mut Gradient) {
    gradient.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
    let gap = gradient
        .stops
        .windows(2)
        .enumerate()
        .max_by(|(_, a), (_, b)| (a[1].at - a[0].at).total_cmp(&(b[1].at - b[0].at)))
        .map(|(i, pair)| {
            (
                i,
                f64::midpoint(pair[0].at, pair[1].at),
                pair[0].color.clone(),
            )
        });
    let (at, after, colour) =
        gap.map_or((0.5, 0, "#808080".to_owned()), |(i, at, c)| (at, i + 1, c));
    gradient.stops.insert(
        after,
        GradientStop {
            at: theme::round(at, 3),
            color: colour,
            extra: opal_model::Extra::new(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picked_colours_keep_typed_opacity() {
        assert_eq!(picked("#00000080", -1.0).as_deref(), Some("#00000080"));
        assert_eq!(picked("#000000", 0.5).as_deref(), Some("#00000080"));
        assert_eq!(picked("ffffff", -1.0).as_deref(), Some("#FFFFFF"));
        assert_eq!(picked("white", 1.0), None);
    }

    #[test]
    fn a_new_stop_splits_the_widest_gap() {
        let mut gradient = edit::starting_gradient("#112233");
        add_stop(&mut gradient);
        assert_eq!(gradient.stops.len(), 3);
        assert!((gradient.stops[1].at - 0.5).abs() < 1e-9);
        assert_eq!(gradient.stops[1].color, "#112233");
    }

    fn titled(title: &str) -> Item {
        Item::new(
            opal_model::ItemId::generate(),
            title,
            opal_model::Body::Theme {
                core: opal_model::Extra::new(),
                content: Box::default(),
            },
        )
    }

    #[test]
    fn a_restore_is_a_step_of_its_own() {
        let mut history = History::<Item>::default();
        let size = Change::Layer {
            layer: "lyrics".into(),
            changes: json!({"format": {"size": 0.06}}),
        };
        let restore = Change::Restore(
            ThemeGroup::Font,
            Box::new(Change::Layer {
                layer: "lyrics".into(),
                changes: json!({"format": {"size": null}}),
            }),
        );
        assert_ne!(size.key(), restore.key());
        history.record(size.key(), titled("one"));
        history.record(restore.key(), titled("two"));
        assert_eq!(history.undo(titled("three")).unwrap().title, "two");
        assert_eq!(history.undo(titled("two")).unwrap().title, "one");

        // It makes the change it holds.
        let mut item = titled("theme");
        theme::change(&mut item, |c| *c = opal_model::theme::ThemeContent::basic());
        restore.apply(&mut item).unwrap();
    }

    #[test]
    fn undo_and_redo_step_through_the_draft() {
        let mut history = History::<Item>::default();
        assert_eq!(history.can(), (false, false));
        history.record("a".into(), titled("one"));
        history.record("b".into(), titled("two"));
        assert_eq!(history.can(), (true, false));
        let back = history.undo(titled("three")).unwrap();
        assert_eq!(back.title, "two");
        assert_eq!(history.can(), (true, true));
        let forward = history.redo(titled("two")).unwrap();
        assert_eq!(forward.title, "three");
        // A new change forgets what could be redone.
        history.undo(titled("three"));
        history.record("c".into(), titled("two"));
        assert_eq!(history.can(), (true, false));
    }

    #[test]
    fn a_run_of_changes_to_one_control_undoes_at_once() {
        let mut history = History::<Item>::default();
        history.record("size".into(), titled("one"));
        history.record("size".into(), titled("two"));
        history.record("size".into(), titled("three"));
        assert_eq!(history.undo(titled("four")).unwrap().title, "one");
        assert!(history.undo(titled("one")).is_none());
    }

    #[test]
    fn pictures_are_sized_by_area() {
        let (w, h) = size_for(16, 9, 640_000.0);
        assert!((f64::from(w) / f64::from(h) - 16.0 / 9.0).abs() < 0.01);
        assert!((f64::from(w * h) - 640_000.0).abs() < 4000.0);
    }
}
