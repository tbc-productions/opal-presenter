//! Text boxes placed by hand on one custom slide (`theme::placement`):
//! stored as fractions of the slide on that slide only, kept through a
//! file with fields Opal doesn't know, and laid out in the same place on
//! screens of every shape. The footer is a box like the others.

use opal_model::theme::item_edit::{Scope, change_overrides};
use opal_model::theme::placement::Placed;
use opal_model::theme::{Canvas, Placeholder, Size, Target, Theme, default_starter, lay_out};
use opal_model::{Item, SectionId};
use serde_json::json;

/// Custom slides: one section of two slides of made-up words.
fn slides() -> Item {
    let file = json!({
        "format": "opal-item", "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7f20", "kind": "slides",
        "title": "Notices", "core": {}, "metadata": {},
        "content": {"sections": [
            {"id": "notices", "type": "other", "slides": [["Amber river morning"], ["Quiet harbour"]]}
        ]}
    });
    Item::from_slice(&serde_json::to_vec(&file).unwrap())
        .unwrap()
        .item
}

fn notices() -> SectionId {
    SectionId::from("notices")
}

/// Where the layer showing `placeholder` is on `item`'s slide `index`, on
/// a screen of `width` × `height`, as fractions of the slide.
fn placed(
    item: &Item,
    index: usize,
    placeholder: &Placeholder,
    (width, height): (f64, f64),
) -> Placed {
    let theme = default_starter();
    let section = notices();
    let resolved = lay_out(
        Theme::from_item(&theme).unwrap(),
        &Target::item(item).slide(&section, index),
        &Canvas::new(width, height),
    );
    let layer = resolved
        .placeholder(placeholder)
        .expect("the layer is shown");
    Placed::of(layer.rect, Size::new(width, height))
}

fn near(a: Placed, b: Placed) -> bool {
    [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
        .iter()
        .all(|(p, q)| (p - q).abs() < 1e-6)
}

const SHAPES: [(&str, (f64, f64)); 3] = [
    ("16:9", (1920.0, 1080.0)),
    ("4:3", (1440.0, 1080.0)),
    ("9:16", (1080.0, 1920.0)),
];

#[test]
fn a_placed_box_is_on_its_slide_only_at_every_shape() {
    let mut item = slides();
    let words = Placed::new(0.1, 0.55, 0.35, 0.25);
    let scope = Scope::Slide {
        section: notices(),
        index: 1,
    };
    change_overrides(
        &mut item,
        &scope,
        &json!({"layers": {"lyrics": words.frame()}}),
    )
    .unwrap();

    for (shape, size) in SHAPES {
        let here = placed(&item, 1, &Placeholder::Lyrics, size);
        assert!(near(here, words), "{shape}: {here:?}");
        let other = placed(&item, 0, &Placeholder::Lyrics, size);
        assert!(!near(other, words), "{shape}: the other slide moved too");
    }
}

#[test]
fn the_footer_moves_like_any_other_box() {
    let mut item = slides();
    let theme = default_starter();
    let resolved = lay_out(
        Theme::from_item(&theme).unwrap(),
        &Target::item(&item).slide(&notices(), 0),
        &Canvas::new(1920.0, 1080.0),
    );
    let footer = resolved
        .placeholder(&Placeholder::Copyright)
        .expect("custom slides have a footer")
        .id
        .clone();
    let corner = Placed::new(0.02, 0.9, 0.3, 0.06);
    let scope = Scope::Slide {
        section: notices(),
        index: 0,
    };
    change_overrides(
        &mut item,
        &scope,
        &json!({"layers": {footer.as_str(): corner.frame()}}),
    )
    .unwrap();
    for (shape, size) in SHAPES {
        let here = placed(&item, 0, &Placeholder::Copyright, size);
        assert!(near(here, corner), "{shape}: {here:?}");
    }
    // The theme keeps its own footer.
    assert_eq!(theme, default_starter());
}

#[test]
fn a_placed_box_keeps_fields_opal_does_not_know_through_a_file() {
    let mut item = slides();
    let scope = Scope::Slide {
        section: notices(),
        index: 1,
    };
    let mut change = json!({"layers": {"lyrics": Placed::new(0.2, 0.2, 0.5, 0.3).frame()}});
    change["layers"]["lyrics"]["frame"]["org.example:snap"] = json!("grid");
    change_overrides(&mut item, &scope, &change).unwrap();

    let text = item.to_canonical_string();
    let loaded = Item::from_slice(text.as_bytes()).unwrap().item;
    assert_eq!(loaded, item);
    assert_eq!(loaded.to_canonical_string(), text);
    let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
    let frame = &stored["theme"]["overrides"]["sections"]["notices"]["slides"]["1"]["layers"]["lyrics"]
        ["frame"];
    assert_eq!(frame["x"]["start"], 0.2);
    assert_eq!(frame["y"]["size"], 0.3);
    assert_eq!(frame["org.example:snap"], "grid");
    assert!(!text.contains("px"), "nothing is stored in pixels: {frame}");

    // Reset to theme takes the slide's frame away.
    change_overrides(
        &mut item,
        &scope,
        &json!({"layers": {"lyrics": Placed::reset()}}),
    )
    .unwrap();
    assert!(near(
        placed(&item, 1, &Placeholder::Lyrics, (1920.0, 1080.0)),
        placed(&item, 0, &Placeholder::Lyrics, (1920.0, 1080.0)),
    ));
}
