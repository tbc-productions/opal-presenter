//! An item's changes to its theme made a property at a time, for the whole
//! item, a section or one slide (`theme::item_edit`): setting, resetting,
//! saving and loading, and which level wins when the slide is laid out.

use opal_model::theme::item_edit::{Scope, change_overrides, clear_overrides, has_changes};
use opal_model::theme::layout::{LayerContent, ResolvedPaint};
use opal_model::theme::{Canvas, Level, Target, Theme, default_starter, lay_out};
use opal_model::validate::{Severity, validate_item};
use opal_model::{Item, SectionId};
use serde_json::{Value, json};

/// A song with two sections of made-up words, two slides each.
fn song() -> Item {
    let file = json!({
        "format": "opal-item", "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7f10", "kind": "song",
        "title": "Sample", "created": "2026-12-01T09:00:00+11:00",
        "modified": "2026-12-01T09:00:00+11:00", "core": {}, "metadata": {},
        "content": {"sections": [
            {"id": "v1", "type": "verse", "slides": [["Amber river"], ["Quiet harbour"]]},
            {"id": "c", "type": "chorus", "slides": [["Silver window"], ["Golden meadow"]]}
        ]}
    });
    Item::from_slice(&serde_json::to_vec(&file).unwrap())
        .unwrap()
        .item
}

fn v1() -> SectionId {
    SectionId::from("v1")
}

fn chorus() -> SectionId {
    SectionId::from("c")
}

fn slide(section: SectionId, index: usize) -> Scope {
    Scope::Slide { section, index }
}

/// The words' size and colour, and the background, as `item`'s slide
/// `index` of `section` shows them with Evening on a 1080p screen.
fn shown(item: &Item, section: &SectionId, index: usize) -> (f64, String, Level) {
    let theme = default_starter();
    let target = Target::item(item).slide(section, index);
    let resolved = lay_out(
        Theme::from_item(&theme).unwrap(),
        &target,
        &Canvas::new(1920.0, 1080.0),
    );
    let lyrics = resolved.layer(&"lyrics".into()).unwrap();
    let LayerContent::Text(text) = &lyrics.content else {
        panic!("the words are text");
    };
    let colour = text.format.color;
    (
        text.format.size,
        format!("#{:02X}{:02X}{:02X}", colour.r, colour.g, colour.b),
        resolved.background_source,
    )
}

fn size(points: f64) -> Value {
    json!({"layers": {"lyrics": {"format": {"size": points / 1080.0}}}})
}

fn colour(hex: &str) -> Value {
    json!({"layers": {"lyrics": {"format": {"color": hex}}}})
}

/// Saving writes the canonical form; loading it back gives the same item.
fn round_trip(item: &Item) -> Item {
    let text = item.to_canonical_string();
    let loaded = Item::from_slice(text.as_bytes()).unwrap().item;
    assert_eq!(&loaded, item, "the item changed on the way through a file");
    assert_eq!(loaded.to_canonical_string(), text);
    loaded
}

fn no_errors(item: &Item) {
    let errors: Vec<_> = validate_item(item)
        .into_iter()
        .filter(|i| i.problem.severity() == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn a_slide_beats_its_section_which_beats_the_item_which_beats_the_theme() {
    let mut item = song();
    let theme_size = shown(&item, &v1(), 0).0;
    assert!((theme_size - 0.072 * 1080.0).abs() < 1e-6);

    change_overrides(&mut item, &Scope::Item, &size(50.0)).unwrap();
    change_overrides(&mut item, &Scope::Section(v1()), &size(60.0)).unwrap();
    change_overrides(&mut item, &slide(v1(), 1), &size(70.0)).unwrap();
    no_errors(&item);
    let item = round_trip(&item);

    assert!(
        (shown(&item, &v1(), 1).0 - 70.0).abs() < 1e-6,
        "the slide's own"
    );
    assert!(
        (shown(&item, &v1(), 0).0 - 60.0).abs() < 1e-6,
        "the section's"
    );
    assert!(
        (shown(&item, &chorus(), 0).0 - 50.0).abs() < 1e-6,
        "the item's"
    );
}

#[test]
fn each_member_comes_from_the_highest_level_that_sets_it() {
    let mut item = song();
    change_overrides(&mut item, &Scope::Item, &colour("#FFD36E")).unwrap();
    change_overrides(&mut item, &slide(chorus(), 0), &size(40.0)).unwrap();
    let (points, hex, _) = shown(&item, &chorus(), 0);
    assert!((points - 40.0).abs() < 1e-6);
    assert_eq!(hex, "#FFD36E", "the slide's size keeps the item's colour");
}

#[test]
fn reset_removes_a_property_here_and_under_it() {
    let mut item = song();
    change_overrides(&mut item, &Scope::Item, &size(50.0)).unwrap();
    change_overrides(&mut item, &Scope::Section(v1()), &size(60.0)).unwrap();
    change_overrides(&mut item, &slide(v1(), 0), &colour("#FF0000")).unwrap();
    change_overrides(&mut item, &slide(v1(), 1), &size(70.0)).unwrap();

    // Resetting the section's size leaves the slide's colour alone.
    let reset = json!({"layers": {"lyrics": {"format": {"size": null}}}});
    change_overrides(&mut item, &Scope::Section(v1()), &reset).unwrap();
    assert!(
        (shown(&item, &v1(), 1).0 - 50.0).abs() < 1e-6,
        "back to the item's"
    );
    assert_eq!(shown(&item, &v1(), 0).1, "#FF0000");

    // Resetting the item's size leaves the theme's everywhere.
    change_overrides(&mut item, &Scope::Item, &reset).unwrap();
    assert!((shown(&item, &chorus(), 1).0 - 0.072 * 1080.0).abs() < 1e-6);
    let overrides = &item.theme.as_ref().unwrap().overrides;
    assert!(overrides.set().layers.is_empty());
    assert_eq!(shown(&item, &v1(), 0).1, "#FF0000");
    round_trip(&item);
}

#[test]
fn clearing_a_scope_removes_everything_at_it_and_under_it() {
    let mut item = song();
    change_overrides(&mut item, &Scope::Item, &size(50.0)).unwrap();
    change_overrides(&mut item, &slide(v1(), 1), &json!({"footer": false})).unwrap();
    change_overrides(&mut item, &slide(chorus(), 0), &size(30.0)).unwrap();

    clear_overrides(&mut item, &slide(v1(), 1));
    assert!(!has_changes(
        &item.theme.as_ref().unwrap().overrides,
        &Scope::Section(v1())
    ));
    assert!(has_changes(
        &item.theme.as_ref().unwrap().overrides,
        &Scope::Section(chorus())
    ));

    clear_overrides(&mut item, &Scope::Item);
    assert_eq!(item.theme, None, "nothing chosen and nothing changed");
    round_trip(&item);
}

#[test]
fn a_change_that_is_undone_leaves_the_item_as_it_was() {
    let mut item = song();
    let before = item.clone();
    change_overrides(&mut item, &slide(v1(), 0), &size(44.0)).unwrap();
    assert_ne!(item, before);
    change_overrides(
        &mut item,
        &slide(v1(), 0),
        &json!({"layers": {"lyrics": {"format": {"size": null}}}}),
    )
    .unwrap();
    assert_eq!(item, before, "no empty levels are left behind");
}

#[test]
fn backgrounds_change_per_slide_and_bring_their_picture_into_the_assets() {
    let mut item = song();
    let picture = "blake3:aa0000000000000000000000000000000000000000000000000000000000000a";
    change_overrides(
        &mut item,
        &slide(v1(), 1),
        &json!({"background": {"kind": "picture", "asset": picture, "fit": "contain"}}),
    )
    .unwrap();
    change_overrides(
        &mut item,
        &Scope::Section(chorus()),
        &json!({"background": {"kind": "colour", "color": "#102030"}}),
    )
    .unwrap();
    assert_eq!(item.assets.len(), 1);
    no_errors(&item);
    let item = round_trip(&item);

    let theme = default_starter();
    let lay = |section: &SectionId, index| {
        lay_out(
            Theme::from_item(&theme).unwrap(),
            &Target::item(&item).slide(section, index),
            &Canvas::new(1920.0, 1080.0),
        )
    };
    // The theme's glow stays on the other slides.
    let plain = lay(&v1(), 0);
    assert!(matches!(
        plain.layers[0].content,
        LayerContent::Shape(ref shape) if matches!(shape.fill, Some(ResolvedPaint::Radial { .. }))
    ));
    // The slide's picture replaces it.
    let pictured = lay(&v1(), 1);
    let LayerContent::Image(media) = &pictured.layers[0].content else {
        panic!(
            "the slide's background is its picture: {:?}",
            pictured.layers[0]
        );
    };
    assert_eq!(media.asset.as_ref().unwrap().as_str(), picture);
    // A colour takes the glow away.
    let coloured = lay(&chorus(), 1);
    assert_eq!(coloured.background.r, 0x10);
    assert!(!coloured.layers.iter().any(|l| l.id.as_str() == "glow"));
    assert_eq!(coloured.background_source, Level::Section(chorus()));

    // Taking the picture away takes it out of the assets too.
    let mut item = item;
    clear_overrides(&mut item, &slide(v1(), 1));
    assert_eq!(item.assets, Vec::new());
}

#[test]
fn background_effects_apply_to_the_theme_background() {
    let mut item = song();
    change_overrides(
        &mut item,
        &Scope::Item,
        &json!({"background": {"filters": [{"type": "blur", "radius": 0.02}]}}),
    )
    .unwrap();
    let theme = default_starter();
    let resolved = lay_out(
        Theme::from_item(&theme).unwrap(),
        &Target::item(&item).slide(&v1(), 0),
        &Canvas::new(1920.0, 1080.0),
    );
    assert_eq!(resolved.layers[0].id.as_str(), "glow");
    assert_eq!(resolved.layers[0].filters.len(), 1);
}

#[test]
fn the_footer_master_rotation_and_box_follow_the_slide() {
    let mut item = song();
    change_overrides(
        &mut item,
        &slide(v1(), 0),
        &json!({
            "footer": false,
            "layers": {"lyrics": {"rotation": 12, "opacity": 0.5,
                "frame": {"x": {"anchor": "start", "start": 0.1, "size": 0.5}}}}
        }),
    )
    .unwrap();
    no_errors(&item);
    let item = round_trip(&item);
    let theme = default_starter();
    let resolved = lay_out(
        Theme::from_item(&theme).unwrap(),
        &Target::item(&item).slide(&v1(), 0),
        &Canvas::new(1920.0, 1080.0),
    );
    let copyright = resolved.layer(&"copyright".into()).unwrap();
    assert!(copyright.hidden);
    let lyrics = resolved.layer(&"lyrics".into()).unwrap();
    assert!((lyrics.rotation - 12.0).abs() < 1e-9);
    assert!((lyrics.opacity - 0.5).abs() < 1e-9);
    assert!((lyrics.rect.width - 0.5 * resolved.safe.width).abs() < 1e-6);

    let other = lay_out(
        Theme::from_item(&theme).unwrap(),
        &Target::item(&item).slide(&v1(), 1),
        &Canvas::new(1920.0, 1080.0),
    );
    assert!(!other.layer(&"copyright".into()).unwrap().hidden);
    assert!(other.layer(&"lyrics".into()).unwrap().rotation.abs() < 1e-9);
}

#[test]
fn changes_a_level_cannot_make_are_refused() {
    let mut item = song();
    assert!(change_overrides(&mut item, &Scope::Item, &json!({"sections": {}})).is_err());
    assert!(change_overrides(&mut item, &Scope::Item, &json!([1])).is_err());
    assert!(
        change_overrides(&mut item, &Scope::Item, &json!({"footer": "yes"})).is_err(),
        "the footer is shown or not"
    );
    assert_eq!(item, song());
}
