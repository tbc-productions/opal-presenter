//! Checking themes and items' changes to them.

use std::collections::BTreeSet;

use crate::error::escape_pointer;
use crate::ids::{AssetRef, SectionId};
use crate::item::Item;
use crate::theme::palette::is_theme_colour as is_colour;
use crate::validate::{Checker, Issue, Problem, check_marks};

use super::format::{Fitting, TextFormat};
use super::layer::{
    Axis, Filter, Frame, Layer, LayerId, LayerPatches, LayerProps, LayerType, Length, Paint,
};
use super::overrides::{BackgroundChange, OverrideSet, ThemeOverrides, is_slide_key};
use super::{ThemeContent, Transition};

struct Ctx<'a> {
    c: &'a mut Checker,
    assets: &'a [AssetRef],
}

impl Ctx<'_> {
    fn push(&mut self, path: impl Into<String>, problem: Problem) {
        self.c.push(path, problem);
    }

    fn unknown(&mut self, path: &str, property: &str, value: &str) {
        self.push(
            path,
            Problem::UnknownThemeValue {
                property: property.to_owned(),
                value: value.to_owned(),
            },
        );
    }

    fn range(&mut self, path: &str, property: &str, value: f64) {
        self.push(
            path,
            Problem::OutOfRange {
                property: property.to_owned(),
                value: value.to_string(),
            },
        );
    }

    /// Reports `value` unless `ok` holds for it.
    fn number(&mut self, path: &str, property: &str, value: Option<f64>, ok: impl Fn(f64) -> bool) {
        if let Some(value) = value
            && !(value.is_finite() && ok(value))
        {
            self.range(path, property, value);
        }
    }

    fn colour(&mut self, path: &str, value: Option<&String>) {
        if let Some(value) = value
            && !is_colour(value)
        {
            self.push(
                path,
                Problem::InvalidColour {
                    value: value.clone(),
                },
            );
        }
    }

    fn asset(&mut self, path: &str, asset: &AssetRef) {
        if !asset.is_valid() {
            self.push(
                path,
                Problem::InvalidAssetRef {
                    value: asset.to_string(),
                },
            );
        } else if !self.assets.contains(asset) {
            self.push(
                path,
                Problem::AssetNotListed {
                    value: asset.to_string(),
                },
            );
        }
    }

    fn length(&mut self, path: &str, property: &str, length: Option<&Length>, non_negative: bool) {
        let Some(length) = length else {
            return;
        };
        for value in length.numbers() {
            if !value.is_finite() || (non_negative && value < 0.0) {
                self.range(path, property, value);
            }
        }
        if let Length::Terms(terms) = length {
            for key in terms.extra.keys() {
                self.unknown(path, property, key);
            }
        }
    }

    fn named(&mut self, path: &str, property: &str, value: Option<(bool, &str)>) {
        if let Some((false, text)) = value {
            self.unknown(path, property, text);
        }
    }

    fn props(&mut self, path: &str, props: &LayerProps) {
        if let Some(frame) = &props.frame {
            self.frame(&format!("{path}/frame"), frame);
        }
        self.number(&format!("{path}/z"), "z", props.z, |_| true);
        self.number(&format!("{path}/opacity"), "opacity", props.opacity, |v| {
            (0.0..=1.0).contains(&v)
        });
        self.number(
            &format!("{path}/rotation"),
            "rotation",
            props.rotation,
            |v| (-360.0..=360.0).contains(&v),
        );
        self.number(&format!("{path}/start"), "start", props.start, |v| v >= 0.0);
        self.number(&format!("{path}/end"), "end", props.end, |v| v >= 0.0);
        let blend = props.blend.as_ref().map(|b| (b.is_known(), b.as_str()));
        self.named(&format!("{path}/blend"), "blend", blend);
        for (index, filter) in props.filters.iter().flatten().enumerate() {
            self.filter(&format!("{path}/filters/{index}"), filter);
        }
        let placeholder = props
            .placeholder
            .as_ref()
            .map(|p| (p.is_known(), p.as_str()));
        self.named(&format!("{path}/placeholder"), "placeholder", placeholder);
        if let Some(format) = &props.format {
            self.format(&format!("{path}/format"), format);
        }
        if let Some(fitting) = &props.fitting {
            self.fitting(&format!("{path}/fitting"), fitting);
        }
        let shape = props.shape.as_ref().map(|s| (s.is_known(), s.as_str()));
        self.named(&format!("{path}/shape"), "shape", shape);
        self.length(
            &format!("{path}/radius"),
            "radius",
            props.radius.as_ref(),
            true,
        );
        if let Some(fill) = &props.fill {
            self.paint(&format!("{path}/fill"), fill);
        }
        if let Some(stroke) = &props.stroke {
            let stroke_path = format!("{path}/stroke");
            self.length(
                &format!("{stroke_path}/width"),
                "stroke.width",
                stroke.width.as_ref(),
                true,
            );
            if let Some(paint) = &stroke.paint {
                self.paint(&format!("{stroke_path}/paint"), paint);
            }
        }
        if let Some(asset) = &props.asset {
            self.asset(&format!("{path}/asset"), asset);
        }
        let fit = props.fit.as_ref().map(|f| (f.is_known(), f.as_str()));
        self.named(&format!("{path}/fit"), "fit", fit);
        if let Some(focus) = &props.focus {
            self.focus(&format!("{path}/focus"), focus.x, focus.y);
        }
    }

    fn background(&mut self, path: &str, change: &BackgroundChange) {
        let kind = change.kind.as_ref().map(|k| (k.is_known(), k.as_str()));
        self.named(&format!("{path}/kind"), "kind", kind);
        self.colour(&format!("{path}/color"), change.color.as_ref());
        if let Some(gradient) = &change.gradient {
            self.paint(
                &format!("{path}/gradient"),
                &Paint::Gradient(gradient.clone()),
            );
        }
        if let Some(asset) = &change.asset {
            self.asset(&format!("{path}/asset"), asset);
        }
        let fit = change.fit.as_ref().map(|f| (f.is_known(), f.as_str()));
        self.named(&format!("{path}/fit"), "fit", fit);
        if let Some(focus) = &change.focus {
            self.focus(&format!("{path}/focus"), focus.x, focus.y);
        }
        for (index, filter) in change.filters.iter().flatten().enumerate() {
            self.filter(&format!("{path}/filters/{index}"), filter);
        }
    }

    fn focus(&mut self, path: &str, x: Option<f64>, y: Option<f64>) {
        let unit = |v: f64| (0.0..=1.0).contains(&v);
        self.number(&format!("{path}/x"), "x", x, unit);
        self.number(&format!("{path}/y"), "y", y, unit);
    }

    fn frame(&mut self, path: &str, frame: &Frame) {
        let area = frame.area.as_ref().map(|a| (a.is_known(), a.as_str()));
        self.named(&format!("{path}/area"), "frame.area", area);
        for (name, axis) in [("x", &frame.x), ("y", &frame.y)] {
            if let Some(axis) = axis {
                self.axis(&format!("{path}/{name}"), name, axis);
            }
        }
        self.number(
            &format!("{path}/aspect"),
            "frame.aspect",
            frame.aspect,
            |v| v > 0.0,
        );
    }

    fn axis(&mut self, path: &str, name: &str, axis: &Axis) {
        let anchor = axis.anchor.as_ref().map(|a| (a.is_known(), a.as_str()));
        self.named(
            &format!("{path}/anchor"),
            &format!("frame.{name}.anchor"),
            anchor,
        );
        for (key, length, non_negative) in [
            ("start", &axis.start, false),
            ("end", &axis.end, false),
            ("size", &axis.size, true),
            ("min", &axis.min, true),
            ("max", &axis.max, true),
        ] {
            self.length(
                &format!("{path}/{key}"),
                &format!("frame.{name}.{key}"),
                length.as_ref(),
                non_negative,
            );
        }
    }

    fn format(&mut self, path: &str, format: &TextFormat) {
        self.number(
            &format!("{path}/weight"),
            "format.weight",
            format.weight,
            |v| (1.0..=1000.0).contains(&v),
        );
        self.length(
            &format!("{path}/size"),
            "format.size",
            format.size.as_ref(),
            true,
        );
        self.colour(&format!("{path}/color"), format.color.as_ref());
        self.colour(&format!("{path}/highlight"), format.highlight.as_ref());
        self.number(
            &format!("{path}/lineHeight"),
            "format.lineHeight",
            format.line_height,
            |v| v > 0.0,
        );
        self.number(
            &format!("{path}/letterSpacing"),
            "format.letterSpacing",
            format.letter_spacing,
            |_| true,
        );
        let align = format.align.as_ref().map(|a| (a.is_known(), a.as_str()));
        self.named(&format!("{path}/align"), "format.align", align);
        let valign = format
            .vertical_align
            .as_ref()
            .map(|a| (a.is_known(), a.as_str()));
        self.named(
            &format!("{path}/verticalAlign"),
            "format.verticalAlign",
            valign,
        );
        let caps = format.caps.as_ref().map(|a| (a.is_known(), a.as_str()));
        self.named(&format!("{path}/caps"), "format.caps", caps);
        if let Some(outline) = &format.outline {
            self.number(
                &format!("{path}/outline/width"),
                "format.outline.width",
                outline.width,
                |v| v >= 0.0,
            );
            self.colour(&format!("{path}/outline/color"), outline.color.as_ref());
        }
        if let Some(shadow) = &format.shadow {
            self.colour(&format!("{path}/shadow/color"), shadow.color.as_ref());
            self.number(
                &format!("{path}/shadow/x"),
                "format.shadow.x",
                shadow.x,
                |_| true,
            );
            self.number(
                &format!("{path}/shadow/y"),
                "format.shadow.y",
                shadow.y,
                |_| true,
            );
            self.number(
                &format!("{path}/shadow/blur"),
                "format.shadow.blur",
                shadow.blur,
                |v| v >= 0.0,
            );
        }
    }

    fn fitting(&mut self, path: &str, fitting: &Fitting) {
        let mode = fitting.mode.as_ref().map(|m| (m.is_known(), m.as_str()));
        self.named(&format!("{path}/mode"), "fitting.mode", mode);
        self.length(
            &format!("{path}/min"),
            "fitting.min",
            fitting.min.as_ref(),
            true,
        );
        self.length(
            &format!("{path}/max"),
            "fitting.max",
            fitting.max.as_ref(),
            true,
        );
    }

    fn filter(&mut self, path: &str, filter: &Filter) {
        if !filter.filter_type.is_known() {
            self.unknown(
                &format!("{path}/type"),
                "filters",
                filter.filter_type.as_str(),
            );
        }
        self.number(&format!("{path}/amount"), "amount", filter.amount, |v| {
            v >= 0.0
        });
        self.length(
            &format!("{path}/radius"),
            "radius",
            filter.radius.as_ref(),
            true,
        );
        self.colour(&format!("{path}/color"), filter.color.as_ref());
        self.number(&format!("{path}/size"), "size", filter.size, |v| {
            (0.0..=1.0).contains(&v)
        });
    }

    fn paint(&mut self, path: &str, paint: &Paint) {
        match paint {
            Paint::Colour(colour) => self.colour(path, Some(colour)),
            Paint::Gradient(gradient) => {
                if !gradient.gradient_type.is_known() {
                    self.unknown(
                        &format!("{path}/type"),
                        "gradient",
                        gradient.gradient_type.as_str(),
                    );
                }
                if gradient.stops.len() < 2 {
                    self.push(format!("{path}/stops"), Problem::GradientWithoutStops {});
                }
                self.number(&format!("{path}/angle"), "angle", gradient.angle, |_| true);
                self.number(&format!("{path}/radius"), "radius", gradient.radius, |v| {
                    v >= 0.0
                });
                if let Some(centre) = &gradient.centre {
                    self.focus(&format!("{path}/centre"), centre.x, centre.y);
                }
                for (index, stop) in gradient.stops.iter().enumerate() {
                    let stop_path = format!("{path}/stops/{index}");
                    self.number(&format!("{stop_path}/at"), "at", Some(stop.at), |v| {
                        (0.0..=1.0).contains(&v)
                    });
                    self.colour(&format!("{stop_path}/color"), Some(&stop.color));
                }
                if let Some(animation) = &gradient.animation {
                    if !animation.effect.is_known() {
                        self.unknown(
                            &format!("{path}/animation/effect"),
                            "gradient animation",
                            animation.effect.as_str(),
                        );
                    }
                    self.number(
                        &format!("{path}/animation/duration"),
                        "duration",
                        animation.duration,
                        |v| v > 0.0,
                    );
                }
            }
        }
    }

    fn transition(&mut self, path: &str, transition: &Transition) {
        if !transition.transition_type.is_known() {
            self.unknown(
                &format!("{path}/type"),
                "transition",
                transition.transition_type.as_str(),
            );
        }
        self.number(
            &format!("{path}/duration"),
            "transition.duration",
            transition.duration,
            |v| v >= 0.0,
        );
        let direction = transition
            .direction
            .as_ref()
            .map(|d| (d.is_known(), d.as_str()));
        self.named(
            &format!("{path}/direction"),
            "transition.direction",
            direction,
        );
    }

    fn patches(&mut self, path: &str, patches: &LayerPatches, exists: &dyn Fn(&LayerId) -> bool) {
        for (id, patch) in patches {
            let patch_path = format!("{path}/{}", escape_pointer(id.as_str()));
            if !id.is_valid() {
                self.push(
                    patch_path.clone(),
                    Problem::InvalidLayerId { id: id.to_string() },
                );
            } else if !exists(id) {
                self.push(
                    patch_path.clone(),
                    Problem::UnknownLayer {
                        layer: id.to_string(),
                    },
                );
            }
            self.props(&patch_path, &patch.props);
        }
    }

    fn layer(&mut self, path: &str, layer: &Layer, ids: &mut BTreeSet<LayerId>) {
        let id = layer.id.to_string();
        if !layer.id.is_valid() {
            self.push(
                format!("{path}/id"),
                Problem::InvalidLayerId { id: id.clone() },
            );
        }
        if !ids.insert(layer.id.clone()) {
            self.push(
                format!("{path}/id"),
                Problem::DuplicateLayerId { id: id.clone() },
            );
        }
        match &layer.layer_type {
            LayerType::Unknown(other) => self.push(
                format!("{path}/type"),
                Problem::UnknownLayerType {
                    layer: id.clone(),
                    layer_type: other.clone(),
                },
            ),
            LayerType::Text if layer.props.placeholder.is_none() => {
                self.push(path, Problem::TextWithoutPlaceholder { layer: id.clone() });
            }
            LayerType::Image if layer.props.asset.is_none() => {
                self.push(path, Problem::MediaWithoutAsset { layer: id.clone() });
            }
            LayerType::Video if layer.props.asset.is_none() && !layer.props.is_feed() => {
                self.push(path, Problem::MediaWithoutAsset { layer: id.clone() });
            }
            _ => {}
        }
        if !layer.layers.is_empty() && layer.layer_type != LayerType::Group {
            self.push(
                format!("{path}/layers"),
                Problem::ChildrenOutsideGroup { layer: id },
            );
        }
        self.props(path, &layer.props);
        for (index, child) in layer.layers.iter().enumerate() {
            self.layer(&format!("{path}/layers/{index}"), child, ids);
        }
    }

    fn fonts(&mut self, base: &str, content: &ThemeContent) {
        for (index, font) in content.fonts.iter().enumerate() {
            let path = format!("{base}/fonts/{index}");
            if font.family.trim().is_empty() {
                self.push(format!("{path}/family"), Problem::EmptyFontFamily {});
            }
            let mut warned = false;
            for (face_index, face) in font.faces.iter().enumerate() {
                let face_path = format!("{path}/faces/{face_index}");
                self.asset(&format!("{face_path}/asset"), &face.asset);
                self.number(&format!("{face_path}/weight"), "weight", face.weight, |v| {
                    (1.0..=1000.0).contains(&v)
                });
                if face.embeddable == Some(false) && !warned {
                    warned = true;
                    self.push(
                        face_path,
                        Problem::FontNotEmbeddable {
                            family: font.family.clone(),
                        },
                    );
                }
            }
        }
    }

    fn set(&mut self, path: &str, set: OverrideSet<'_>, exists: &dyn Fn(&LayerId) -> bool) {
        if let Some(master) = set.master
            && !master.is_valid()
        {
            self.push(
                format!("{path}/master"),
                Problem::InvalidMasterId {
                    id: master.to_string(),
                },
            );
        }
        if let Some(background) = set.background {
            self.background(&format!("{path}/background"), background);
        }
        if let Some(transition) = set.transition {
            self.transition(&format!("{path}/transition"), transition);
        }
        self.patches(&format!("{path}/layers"), set.layers, exists);
    }
}

/// Checks a theme item's content.
pub(crate) fn check_theme(c: &mut Checker, content: &ThemeContent, assets: &[AssetRef]) {
    let mut ctx = Ctx { c, assets };
    let base = "/content";
    ctx.colour(&format!("{base}/background"), content.background.as_ref());
    // The palette's own colours are colours, not names of others.
    if let Some(palette) = &content.palette {
        for key in super::PaletteKey::ALL {
            if let Some(value) = palette.get(&key)
                && !crate::text::is_colour(value)
            {
                ctx.push(
                    format!("{base}/palette/{}", key.as_str()),
                    Problem::InvalidColour {
                        value: value.to_owned(),
                    },
                );
            }
        }
    }
    if let Some(format) = &content.format {
        ctx.format(&format!("{base}/format"), format);
    }
    if let Some(fitting) = &content.fitting {
        ctx.fitting(&format!("{base}/fitting"), fitting);
    }
    if let Some(transition) = &content.transition {
        ctx.transition(&format!("{base}/transition"), transition);
    }
    for (id, marks) in &content.style_overrides {
        check_marks(ctx.c, &format!("{base}/styleOverrides/{id}"), &marks.marks);
    }
    ctx.fonts(base, content);

    let mut ids = BTreeSet::new();
    for (index, layer) in content.layers.iter().enumerate() {
        ctx.layer(&format!("{base}/layers/{index}"), layer, &mut ids);
    }
    let shared: BTreeSet<LayerId> = content
        .layers
        .iter()
        .flat_map(Layer::walk)
        .map(|l| l.id.clone())
        .collect();
    let mut master_ids = BTreeSet::new();
    for (index, master) in content.masters.iter().enumerate() {
        let path = format!("{base}/masters/{index}");
        let id = master.id.to_string();
        if !master.id.is_valid() {
            ctx.push(
                format!("{path}/id"),
                Problem::InvalidMasterId { id: id.clone() },
            );
        }
        if !master_ids.insert(&master.id) {
            ctx.push(
                format!("{path}/id"),
                Problem::DuplicateMasterId { id: id.clone() },
            );
        }
        if master.name.trim().is_empty() {
            ctx.push(format!("{path}/name"), Problem::EmptyMasterName { id });
        }
        ctx.colour(&format!("{path}/background"), master.background.as_ref());
        if let Some(format) = &master.format {
            ctx.format(&format!("{path}/format"), format);
        }
        if let Some(fitting) = &master.fitting {
            ctx.fitting(&format!("{path}/fitting"), fitting);
        }
        if let Some(transition) = &master.transition {
            ctx.transition(&format!("{path}/transition"), transition);
        }
        for (layer_index, layer) in master.layers.iter().enumerate() {
            ctx.layer(&format!("{path}/layers/{layer_index}"), layer, &mut ids);
        }
        ctx.patches(
            &format!("{path}/layerOverrides"),
            &master.layer_overrides,
            &|id| shared.contains(id),
        );
    }
}

/// Checks an item's changes to its theme (`theme.overrides`), without
/// the theme: shapes, values, assets and section ids.
pub(crate) fn check_overrides(c: &mut Checker, item: &Item, overrides: &ThemeOverrides) {
    let sections: Option<BTreeSet<&SectionId>> = item
        .body
        .lyrics()
        .map(|lyrics| lyrics.sections.iter().map(|s| &s.id).collect());
    let assets = item.asset_refs();
    let mut ctx = Ctx { c, assets: &assets };
    let base = "/theme/overrides";
    let any = |_: &LayerId| true;
    ctx.set(base, overrides.set(), &any);
    for (section, changes) in &overrides.sections {
        let path = format!("{base}/sections/{}", escape_pointer(section.as_str()));
        if !section.is_valid() {
            ctx.push(
                path.clone(),
                Problem::InvalidSectionId {
                    id: section.to_string(),
                },
            );
        } else if let Some(sections) = &sections
            && !sections.contains(section)
        {
            ctx.push(
                path.clone(),
                Problem::UnknownSectionInThemeOverride {
                    section: section.to_string(),
                },
            );
        }
        ctx.set(&path, changes.set(), &any);
        for (key, slide) in &changes.slides {
            let slide_path = format!("{path}/slides/{}", escape_pointer(key));
            if !is_slide_key(key) {
                ctx.push(
                    slide_path.clone(),
                    Problem::InvalidSlideKey { key: key.clone() },
                );
            }
            ctx.set(&slide_path, slide.set(), &any);
        }
    }
}

/// Checks an item's changes against the theme it uses: masters and layers
/// it names that the theme does not have. These are warnings, since the
/// theme may have changed since the item was saved.
#[must_use]
pub fn validate_theme_use(item: &Item, theme: &ThemeContent) -> Vec<Issue> {
    let mut c = Checker { issues: Vec::new() };
    let Some(overrides) = item.theme.as_ref().map(|d| &d.overrides) else {
        return c.issues;
    };
    let base = "/theme/overrides";
    let mut check = |path: &str, set: OverrideSet<'_>| {
        if let Some(master) = set.master
            && theme.master(master).is_none()
        {
            c.push(
                format!("{path}/master"),
                Problem::UnknownMaster {
                    master: master.to_string(),
                },
            );
        }
        for id in set.layers.keys() {
            if theme.layer(id).is_none() {
                c.push(
                    format!("{path}/layers/{}", escape_pointer(id.as_str())),
                    Problem::UnknownThemeLayer {
                        layer: id.to_string(),
                    },
                );
            }
        }
    };
    check(base, overrides.set());
    for (section, changes) in &overrides.sections {
        let path = format!("{base}/sections/{}", escape_pointer(section.as_str()));
        check(&path, changes.set());
        for (key, slide) in &changes.slides {
            check(
                &format!("{path}/slides/{}", escape_pointer(key)),
                slide.set(),
            );
        }
    }
    c.issues
}
