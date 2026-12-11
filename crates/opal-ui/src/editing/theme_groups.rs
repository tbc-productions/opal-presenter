//! The theme editor's groups of settings measured against what a new theme
//! starts with, and the changes that put a group back
//! (`theme.reset_group`).
//!
//! "What a new theme starts with" is the plain theme `library.new_theme`
//! makes without a starter, [`ThemeContent::basic`], and nothing else. A
//! text layer is measured against the new theme's layer for the same
//! words (the main words, the second language…); a kind of layer a new
//! theme has none of (the footer, a title) against a layer with nothing of
//! its own in the new theme, in the usual place for its kind.
//!
//! Text groups are compared as the inspector shows them ([`TextLook`]).
//! Restoring one first takes the layer's own values in the group away, so
//! it follows the theme again; where the theme's own text settings still
//! differ from a new theme's, the layer is given the new theme's values.

use opal_api::ThemeGroup;
use opal_model::theme::edit::{self, Background};
use opal_model::theme::{
    Canvas, Colour, Layer, LayerId, LayerType, ResolvedLayer, Target, Theme, ThemeContent,
    ThemeSource, lay_out,
};
use serde_json::{Value, json};

use super::theme::{self, TextLook};

/// The canvas text is measured on: points are measured on a screen 1080
/// pixels high.
const CANVAS: (f64, f64) = (1920.0, 1080.0);

/// What a new plain theme starts with.
#[must_use]
pub fn new_theme() -> ThemeContent {
    ThemeContent::basic()
}

/// What restoring a group changes in the theme.
#[derive(Debug, Clone, PartialEq)]
pub enum Restore {
    /// The theme's own settings, as `theme.change` writes them.
    Theme(Value),
    /// The text layer, as `theme.change_layer` writes a change.
    Layer(Value),
    /// The background.
    Background(Box<Background>),
}

/// The groups of `content` that differ from a new theme's: the
/// background, the transition and, with `layer`, that text layer's
/// groups.
#[must_use]
pub fn changed(content: &ThemeContent, layer: Option<&LayerId>) -> Vec<ThemeGroup> {
    let fresh = new_theme();
    let mut groups = Vec::new();
    if !same_background(&edit::background(content), &edit::background(&fresh)) {
        groups.push(ThemeGroup::Background);
    }
    if let Some(id) = layer
        && let Some(now) = laid_out(content, id)
        && let Some((fresh, fresh_id)) = counterpart(content, id)
        && let Some(then) = laid_out(&fresh, &fresh_id)
    {
        let (look, default) = (look(&now), look(&then));
        for group in ThemeGroup::ALL.into_iter().filter(|g| g.is_text()) {
            let same = if group == ThemeGroup::Position {
                same_place(&now, &then)
            } else {
                same_look(group, &look, &default)
            };
            if !same {
                groups.push(group);
            }
        }
    }
    if transition(content) != transition(&fresh) {
        groups.push(ThemeGroup::Transition);
    }
    groups
}

/// What puts `group` of `content` back as a new theme has it: for a text
/// layer's group, the text layer `layer`. `None` when there is nothing to
/// restore it from.
#[must_use]
pub fn restore(
    content: &ThemeContent,
    layer: Option<&LayerId>,
    group: ThemeGroup,
) -> Option<Restore> {
    let fresh = new_theme();
    match group {
        ThemeGroup::Background => Some(Restore::Background(Box::new(edit::background(&fresh)))),
        ThemeGroup::Transition => Some(Restore::Theme(json!({
            "transition": fresh
                .transition
                .as_ref()
                .and_then(|t| serde_json::to_value(t).ok())
                .unwrap_or(Value::Null),
        }))),
        _ => {
            let id = layer?;
            let (fresh, fresh_id) = counterpart(content, id)?;
            if group == ThemeGroup::Position {
                let frame = fresh
                    .layer(&fresh_id)?
                    .props
                    .frame
                    .as_ref()
                    .and_then(|f| serde_json::to_value(f).ok())
                    .unwrap_or_else(|| json!({}));
                return Some(Restore::Layer(theme::whole_frame(&frame)));
            }
            let default = look(&laid_out(&fresh, &fresh_id)?);
            let mut change = followed(group);
            // Does the theme's own text look like a new theme's, once the
            // layer has none of its own?
            let mut after = content.clone();
            let follows = edit::change_layer(&mut after, id.as_str(), &change).is_ok()
                && laid_out(&after, id).is_some_and(|l| same_look(group, &look(&l), &default));
            if !follows {
                put_over(&mut change, &given(group, &default));
            }
            Some(Restore::Layer(change))
        }
    }
}

/// The layer `id` of `content` as laid out on a 1080p screen.
fn laid_out(content: &ThemeContent, id: &LayerId) -> Option<ResolvedLayer> {
    let resolved = lay_out(
        Theme {
            content,
            id: None,
            title: "",
            source: ThemeSource::Direct,
        },
        &Target::theme_only(),
        &Canvas::new(CANVAS.0, CANVAS.1),
    );
    resolved.layer(id).cloned()
}

fn look(layer: &ResolvedLayer) -> TextLook {
    theme::text_look(
        layer,
        opal_model::theme::Size {
            width: CANVAS.0,
            height: CANVAS.1,
        },
    )
}

/// The new theme, and the layer in it that stands for `content`'s layer
/// `id`: its layer for the same words, or a layer of the same kind with
/// nothing of its own, in the usual place for its kind.
fn counterpart(content: &ThemeContent, id: &LayerId) -> Option<(ThemeContent, LayerId)> {
    let layer = content.layer(id)?;
    if layer.layer_type != LayerType::Text {
        return None;
    }
    let mut fresh = new_theme();
    let placeholder = layer.props.placeholder.clone();
    let same = placeholder.as_ref().and_then(|p| {
        fresh
            .layers
            .iter()
            .find(|l| l.props.placeholder.as_ref() == Some(p))
            .map(|l| l.id.clone())
    });
    if let Some(same) = same {
        return Some((fresh, same));
    }
    let mut blank = Layer::new(id.as_str(), LayerType::Text);
    blank.props.placeholder.clone_from(&placeholder);
    fresh.layers.push(blank);
    edit::change_layer(
        &mut fresh,
        id.as_str(),
        &theme::standard_frame(placeholder.as_ref()),
    )
    .ok()?;
    Some((fresh, id.clone()))
}

/// The change that takes a layer's own values in `group` away.
fn followed(group: ThemeGroup) -> Value {
    match group {
        ThemeGroup::Font => json!({"format": {
            "font": null, "weight": null, "italic": null, "size": null, "color": null, "caps": null,
            "underline": null, "strikethrough": null, "position": null,
        }}),
        ThemeGroup::Paragraph => json!({"format": {
            "align": null, "verticalAlign": null, "lineHeight": null, "letterSpacing": null,
        }}),
        ThemeGroup::Outline => json!({"format": {"outline": null}}),
        ThemeGroup::Shadow => json!({"format": {"shadow": null}}),
        ThemeGroup::Fitting => json!({"fitting": null}),
        _ => json!({}),
    }
}

/// The change that gives a layer `look`'s values in `group`.
fn given(group: ThemeGroup, look: &TextLook) -> Value {
    let enum_value = |v: Result<Value, serde_json::Error>| v.unwrap_or(Value::Null);
    let size = |points: f64| theme::round(theme::fraction_of_points(points), 5);
    match group {
        ThemeGroup::Font => json!({"format": {
            "font": look.font,
            "weight": look.weight,
            "italic": look.italic,
            "size": size(look.size),
            "color": look.colour,
            "caps": enum_value(serde_json::to_value(&look.caps)),
            "underline": look.lines == 1,
            "strikethrough": look.lines == 2,
            "position": enum_value(serde_json::to_value(&look.position)),
        }}),
        ThemeGroup::Paragraph => json!({"format": {
            "align": enum_value(serde_json::to_value(&look.align)),
            "verticalAlign": enum_value(serde_json::to_value(&look.valign)),
            "lineHeight": look.line_height,
            "letterSpacing": theme::round(look.letter_spacing / 100.0, 5),
        }}),
        ThemeGroup::Outline => {
            theme::flag_change("outline", look.outline, look).unwrap_or_else(|| json!({}))
        }
        ThemeGroup::Shadow => {
            theme::flag_change("shadow", look.shadow, look).unwrap_or_else(|| json!({}))
        }
        ThemeGroup::Fitting => json!({"fitting": {
            "mode": enum_value(serde_json::to_value(&look.fit)),
            "min": size(look.fit_min),
            "max": look.fit_max.map(size),
            "consistent": look.consistent,
        }}),
        _ => json!({}),
    }
}

/// Puts `over` over `change`: groups member by member, other values (and
/// a group over a null) replace.
fn put_over(change: &mut Value, over: &Value) {
    match (change, over) {
        (Value::Object(change), Value::Object(over)) => {
            for (key, value) in over {
                match change.get_mut(key) {
                    Some(existing) if existing.is_object() && value.is_object() => {
                        put_over(existing, value);
                    }
                    _ => {
                        change.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        (change, over) => *change = over.clone(),
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.051
}

fn same_colour(a: &str, b: &str) -> bool {
    match (Colour::parse(a), Colour::parse(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a.eq_ignore_ascii_case(b),
    }
}

/// Whether `a` and `b` look the same in `group`, as the inspector shows
/// them.
fn same_look(group: ThemeGroup, a: &TextLook, b: &TextLook) -> bool {
    match group {
        ThemeGroup::Font => {
            a.font.eq_ignore_ascii_case(&b.font)
                && close(a.weight, b.weight)
                && a.italic == b.italic
                && close(a.size, b.size)
                && same_colour(&a.colour, &b.colour)
                && a.caps == b.caps
        }
        ThemeGroup::Paragraph => {
            a.align == b.align
                && a.valign == b.valign
                && close(a.line_height, b.line_height)
                && close(a.letter_spacing, b.letter_spacing)
        }
        ThemeGroup::Outline => {
            a.outline == b.outline
                && (!a.outline
                    || (close(a.outline_width, b.outline_width)
                        && same_colour(&a.outline_colour, &b.outline_colour)))
        }
        ThemeGroup::Shadow => {
            a.shadow == b.shadow
                && (!a.shadow
                    || (same_colour(&a.shadow_colour, &b.shadow_colour)
                        && close(a.shadow_x, b.shadow_x)
                        && close(a.shadow_y, b.shadow_y)
                        && close(a.shadow_blur, b.shadow_blur)))
        }
        ThemeGroup::Fitting => {
            a.fit == b.fit
                && close(a.fit_min, b.fit_min)
                && match (a.fit_max, b.fit_max) {
                    (Some(a), Some(b)) => close(a, b),
                    (a, b) => a.is_none() && b.is_none(),
                }
                && a.consistent == b.consistent
        }
        _ => true,
    }
}

/// Whether two layers sit in the same place: the same area, and boxes
/// within half a pixel of each other on a 1080p screen.
fn same_place(a: &ResolvedLayer, b: &ResolvedLayer) -> bool {
    let area = |l: &ResolvedLayer| l.props.frame.as_ref().and_then(|f| f.area.clone());
    let near = |x: f64, y: f64| (x - y).abs() < 0.5;
    area(a) == area(b)
        && near(a.rect.x, b.rect.x)
        && near(a.rect.y, b.rect.y)
        && near(a.rect.width, b.rect.width)
        && near(a.rect.height, b.rect.height)
}

fn same_background(a: &Background, b: &Background) -> bool {
    let colour = |bg: &Background| {
        bg.colour
            .as_deref()
            .map(|c| Colour::parse(c).ok_or(c.to_ascii_uppercase()))
    };
    a.kind == b.kind
        && colour(a) == colour(b)
        && a.gradient == b.gradient
        && a.asset == b.asset
        && a.fit == b.fit
        && a.focus == b.focus
        && a.start == b.start
        && a.end == b.end
}

/// The transition as it plays: its kind, length, direction and whether
/// the footer takes part.
#[allow(clippy::cast_possible_truncation, reason = "tenths of a few seconds")]
fn transition(content: &ThemeContent) -> (String, i64, Option<String>, bool) {
    let t = content.transition.as_ref();
    let value = t
        .and_then(|t| serde_json::to_value(t).ok())
        .unwrap_or(Value::Null);
    (
        value["type"].as_str().unwrap_or("fade").to_owned(),
        // Tenths of a second, as the inspector shows it.
        (value["duration"].as_f64().unwrap_or(0.5) * 10.0).round() as i64,
        value["direction"].as_str().map(str::to_owned),
        value["animateFooter"].as_bool().unwrap_or(false),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lyrics() -> LayerId {
        LayerId::from("lyrics")
    }

    /// A new theme with its words' font and shadow changed, and the
    /// changes made to the theme's own text settings too.
    fn changed_theme() -> ThemeContent {
        let mut content = new_theme();
        edit::change_layer(
            &mut content,
            "lyrics",
            &json!({"format": {"font": "Noto Serif", "size": 0.09, "shadow": {"x": 0.1, "color": "#1F5F8BCC"}}}),
        )
        .unwrap();
        edit::change_theme(&mut content, &json!({"format": {"weight": 400}})).unwrap();
        content
    }

    fn apply(content: &mut ThemeContent, id: &LayerId, restore: Restore) {
        match restore {
            Restore::Layer(change) => edit::change_layer(content, id.as_str(), &change).unwrap(),
            Restore::Theme(change) => edit::change_theme(content, &change).unwrap(),
            Restore::Background(_) => panic!("not a background"),
        }
    }

    #[test]
    fn a_new_theme_has_nothing_to_restore() {
        let content = new_theme();
        for layer in theme::text_layers(&content) {
            assert_eq!(changed(&content, Some(&layer.id)), [], "{}", layer.id);
        }
    }

    #[test]
    fn the_changed_groups_are_found() {
        let content = changed_theme();
        assert_eq!(
            changed(&content, Some(&lyrics())),
            [ThemeGroup::Font, ThemeGroup::Shadow]
        );
        // The second language follows the theme's weight too.
        assert_eq!(
            changed(&content, Some(&LayerId::from("secondary"))),
            [ThemeGroup::Font]
        );
    }

    #[test]
    fn restoring_a_group_restores_only_that_group() {
        let mut content = changed_theme();
        let restore = restore(&content, Some(&lyrics()), ThemeGroup::Shadow).unwrap();
        apply(&mut content, &lyrics(), restore);
        assert_eq!(changed(&content, Some(&lyrics())), [ThemeGroup::Font]);
        let font = content
            .layer(&lyrics())
            .unwrap()
            .props
            .format
            .clone()
            .unwrap();
        assert_eq!(font.font.as_deref(), Some("Noto Serif"), "the font is kept");

        // The weight comes from the theme's own text, so the layer is
        // given a new theme's.
        let restore = super::restore(&content, Some(&lyrics()), ThemeGroup::Font).unwrap();
        let Restore::Layer(change) = &restore else {
            panic!("a layer change");
        };
        assert_eq!(change["format"]["weight"], 700.0);
        apply(&mut content, &lyrics(), restore);
        assert_eq!(changed(&content, Some(&lyrics())), []);
    }

    #[test]
    fn a_layer_that_only_follows_the_theme_loses_its_own_values() {
        let mut content = new_theme();
        edit::change_layer(
            &mut content,
            "lyrics",
            &json!({"format": {"align": "start", "lineHeight": 1.6}}),
        )
        .unwrap();
        assert_eq!(changed(&content, Some(&lyrics())), [ThemeGroup::Paragraph]);
        let restore = restore(&content, Some(&lyrics()), ThemeGroup::Paragraph).unwrap();
        apply(&mut content, &lyrics(), restore);
        assert_eq!(changed(&content, Some(&lyrics())), []);
        let own = content.layer(&lyrics()).unwrap().props.format.clone();
        assert!(
            own.is_none_or(|f| f.align.is_none() && f.line_height.is_none()),
            "nothing of its own is left"
        );
    }

    #[test]
    fn the_box_the_background_and_the_transition_come_back() {
        let mut content = new_theme();
        edit::change_layer(
            &mut content,
            "lyrics",
            &json!({"frame": {"area": "canvas", "x": {"anchor": "start", "start": 0.1, "size": 0.5}}}),
        )
        .unwrap();
        edit::change_theme(
            &mut content,
            &json!({"transition": {"type": "push", "duration": 1.2, "direction": "left"}}),
        )
        .unwrap();
        let mut item = opal_model::Item::new(
            opal_model::ItemId::generate(),
            "Changed",
            opal_model::Body::Theme {
                core: opal_model::Extra::new(),
                content: Box::new(content),
            },
        );
        let content = theme::content(&item).unwrap().clone();
        let mut background = edit::background(&content);
        background.colour = Some("#24426B".into());
        edit::set_background(&mut item, background).unwrap();
        let content = theme::content(&item).unwrap().clone();
        assert_eq!(
            changed(&content, Some(&lyrics())),
            [
                ThemeGroup::Background,
                ThemeGroup::Position,
                ThemeGroup::Transition
            ]
        );

        let mut content = content;
        let position = restore(&content, Some(&lyrics()), ThemeGroup::Position).unwrap();
        apply(&mut content, &lyrics(), position);
        let transition = restore(&content, None, ThemeGroup::Transition).unwrap();
        apply(&mut content, &lyrics(), transition);
        let Some(Restore::Background(background)) = restore(&content, None, ThemeGroup::Background)
        else {
            panic!("a background");
        };
        theme::change(&mut item, |c| *c = content.clone());
        edit::set_background(&mut item, *background).unwrap();
        let content = theme::content(&item).unwrap();
        assert_eq!(changed(content, Some(&lyrics())), []);
    }

    #[test]
    fn a_footer_is_measured_against_its_usual_place() {
        let mut content = new_theme();
        let mut footer = Layer::new("copyright", LayerType::Text);
        footer.props.placeholder = Some(opal_model::theme::Placeholder::Copyright);
        content.layers.push(footer);
        let id = LayerId::from("copyright");
        assert_eq!(changed(&content, Some(&id)), [ThemeGroup::Position]);
        let restore = restore(&content, Some(&id), ThemeGroup::Position).unwrap();
        apply(&mut content, &id, restore);
        assert_eq!(changed(&content, Some(&id)), []);
    }
}
