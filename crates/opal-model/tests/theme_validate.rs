//! Validation of themes and of items' changes to them.

use crate::support;

use opal_model::validate::{validate_item, validate_theme_use};
use opal_model::{Item, Problem, Severity};

fn example(name: &str) -> Item {
    let path = support::repo().join("schemas/examples").join(name);
    Item::from_slice(&std::fs::read(path).unwrap())
        .unwrap()
        .item
}

/// The problems in a theme whose `content` is `content`.
fn theme_problems(content: &str) -> Vec<(String, Problem)> {
    let text = format!(
        r#"{{"format": "opal-item", "version": 1, "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a20",
        "kind": "theme", "title": "Test", "content": {content}}}"#
    );
    let item = Item::from_slice(text.as_bytes()).unwrap().item;
    validate_item(&item)
        .into_iter()
        .map(|i| (i.path, i.problem))
        .collect()
}

#[test]
#[allow(clippy::too_many_lines)] // One table of theme problems.
fn theme_problems_are_found() {
    let cases: &[(&str, &str, Problem)] = &[
        (
            r#"{"layers": [{"id": "a", "type": "shape"}, {"id": "a", "type": "shape"}]}"#,
            "/content/layers/1/id",
            Problem::DuplicateLayerId { id: "a".into() },
        ),
        (
            r#"{"layers": [{"id": "a b", "type": "shape"}]}"#,
            "/content/layers/0/id",
            Problem::InvalidLayerId { id: "a b".into() },
        ),
        (
            r#"{"layers": [{"id": "h", "type": "hologram"}]}"#,
            "/content/layers/0/type",
            Problem::UnknownLayerType {
                layer: "h".into(),
                layer_type: "hologram".into(),
            },
        ),
        (
            r#"{"layers": [{"id": "t", "type": "text"}]}"#,
            "/content/layers/0",
            Problem::TextWithoutPlaceholder { layer: "t".into() },
        ),
        (
            r#"{"layers": [{"id": "v", "type": "video"}]}"#,
            "/content/layers/0",
            Problem::MediaWithoutAsset { layer: "v".into() },
        ),
        (
            r#"{"layers": [{"id": "s", "type": "shape", "opacity": 1.5}]}"#,
            "/content/layers/0/opacity",
            Problem::OutOfRange {
                property: "opacity".into(),
                value: "1.5".into(),
            },
        ),
        (
            r#"{"layers": [{"id": "s", "type": "shape", "frame": {"x": {"anchor": "middle"}}}]}"#,
            "/content/layers/0/frame/x/anchor",
            Problem::UnknownThemeValue {
                property: "frame.x.anchor".into(),
                value: "middle".into(),
            },
        ),
        (
            r#"{"layers": [{"id": "s", "type": "shape", "frame": {"y": {"size": -0.5}}}]}"#,
            "/content/layers/0/frame/y/size",
            Problem::OutOfRange {
                property: "frame.y.size".into(),
                value: "-0.5".into(),
            },
        ),
        (
            r#"{"layers": [{"id": "s", "type": "shape", "frame": {"y": {"size": {"vh": 1}}}}]}"#,
            "/content/layers/0/frame/y/size",
            Problem::UnknownThemeValue {
                property: "frame.y.size".into(),
                value: "vh".into(),
            },
        ),
        (
            r#"{"layers": [{"id": "s", "type": "shape", "fill": {"type": "linear", "stops": []}}]}"#,
            "/content/layers/0/fill/stops",
            Problem::GradientWithoutStops {},
        ),
        (
            r##"{"layers": [{"id": "s", "type": "shape", "fill": {"type": "linear", "stops": [{"at": 0, "color": "#000000"}, {"at": 1, "color": "#FFFFFF"}], "animation": {"effect": "wiggle", "duration": 10}}}]}"##,
            "/content/layers/0/fill/animation/effect",
            Problem::UnknownThemeValue {
                property: "gradient animation".into(),
                value: "wiggle".into(),
            },
        ),
        (
            r##"{"layers": [{"id": "s", "type": "shape", "fill": {"type": "linear", "stops": [{"at": 0, "color": "#000000"}, {"at": 1, "color": "#FFFFFF"}], "animation": {"effect": "wave", "duration": 0}}}]}"##,
            "/content/layers/0/fill/animation/duration",
            Problem::OutOfRange {
                property: "duration".into(),
                value: "0".into(),
            },
        ),
        (
            r#"{"format": {"color": "white"}}"#,
            "/content/format/color",
            Problem::InvalidColour {
                value: "white".into(),
            },
        ),
        (
            r#"{"format": {"weight": 0}}"#,
            "/content/format/weight",
            Problem::OutOfRange {
                property: "format.weight".into(),
                value: "0".into(),
            },
        ),
        (
            r#"{"layers": [{"id": "i", "type": "image", "asset": "blake3:0000000000000000000000000000000000000000000000000000000000000000"}]}"#,
            "/content/layers/0/asset",
            Problem::AssetNotListed {
                value: "blake3:0000000000000000000000000000000000000000000000000000000000000000"
                    .into(),
            },
        ),
        (
            r#"{"masters": [{"id": "m", "name": "M"}, {"id": "m", "name": ""}]}"#,
            "/content/masters/1/id",
            Problem::DuplicateMasterId { id: "m".into() },
        ),
        (
            r#"{"masters": [{"id": "m", "name": ""}]}"#,
            "/content/masters/0/name",
            Problem::EmptyMasterName { id: "m".into() },
        ),
        (
            r#"{"layers": [{"id": "s", "type": "shape"}], "masters": [{"id": "m", "name": "M",
                "layers": [{"id": "own", "type": "shape"}], "layerOverrides": {"own": {"hidden": true}}}]}"#,
            "/content/masters/0/layerOverrides/own",
            Problem::UnknownLayer {
                layer: "own".into(),
            },
        ),
        (
            r#"{"transition": {"type": "spin", "duration": -1}}"#,
            "/content/transition/duration",
            Problem::OutOfRange {
                property: "transition.duration".into(),
                value: "-1".into(),
            },
        ),
        (
            r#"{"fonts": [{"family": "X", "faces": []}, {"family": ""}]}"#,
            "/content/fonts/1/family",
            Problem::EmptyFontFamily {},
        ),
    ];
    for (content, path, problem) in cases {
        let found = theme_problems(content);
        assert!(
            found.iter().any(|(p, q)| p == path && q == problem),
            "{content}: expected {problem:?} at {path}, found {found:?}"
        );
    }
}

#[test]
fn fonts_that_cannot_be_embedded_are_a_warning() {
    let found = theme_problems(
        r#"{"fonts": [{"family": "Closed", "faces": [{"asset": "blake3:1111111111111111111111111111111111111111111111111111111111111111", "embeddable": false}]}]}"#,
    );
    let warning = found
        .iter()
        .find(|(_, p)| matches!(p, Problem::FontNotEmbeddable { .. }))
        .unwrap();
    assert_eq!(warning.1.severity(), Severity::Warning);
}

#[test]
fn item_changes_are_checked() {
    let mut welcome = example("welcome.opal");
    assert_eq!(validate_item(&welcome), []);
    let light = example("opal-light.opal");
    let light_content = light.body.theme().unwrap();
    assert_eq!(validate_theme_use(&welcome, light_content), []);

    let overrides = &mut welcome.theme.as_mut().unwrap().overrides;
    overrides.master = Some("missing".into());
    let section = overrides
        .sections
        .get_mut(&opal_model::SectionId::from("wifi"))
        .unwrap();
    let slide = section.slides.remove("0").unwrap();
    section.slides.insert("01".into(), slide);
    overrides.sections.insert(
        "chorus".into(),
        opal_model::theme::SectionOverrides::default(),
    );
    overrides
        .layers
        .insert("ghost".into(), opal_model::theme::LayerPatch::default());

    let problems: Vec<_> = validate_item(&welcome)
        .into_iter()
        .map(|i| i.problem)
        .collect();
    assert!(problems.contains(&Problem::InvalidSlideKey { key: "01".into() }));
    assert!(problems.contains(&Problem::UnknownSectionInThemeOverride {
        section: "chorus".into()
    }));
    let against: Vec<_> = validate_theme_use(&welcome, light_content)
        .into_iter()
        .map(|i| (i.path, i.problem))
        .collect();
    assert!(against.contains(&(
        "/theme/overrides/master".into(),
        Problem::UnknownMaster {
            master: "missing".into()
        }
    )));
    assert!(against.contains(&(
        "/theme/overrides/layers/ghost".into(),
        Problem::UnknownThemeLayer {
            layer: "ghost".into()
        }
    )));
}
