//! Reading and writing files: canonical round trips, the JSON Schema,
//! non-canonical input, versions and unknown fields.

use crate::support;

use opal_model::{
    Body, Item, ItemId, Kind, LibraryManifest, LoadError, VersionStatus, validate::validate_item,
    validate::validate_manifest,
};
use serde_json::{Value, json};
use support::{Schemas, example_items, files, fixtures, repo};

fn item_files() -> Vec<std::path::PathBuf> {
    let mut all = example_items();
    all.extend(files(&fixtures(), "opal"));
    all.extend(files(&repo().join("crates/opal-model/themes"), "opal"));
    all.extend(files(&repo().join("crates/opal-model/styles"), "opal"));
    all
}

fn manifest_files() -> Vec<std::path::PathBuf> {
    let mut all = files(&repo().join("schemas/examples"), "opal-library");
    all.extend(files(&fixtures(), "opal-library"));
    all
}

#[test]
fn canonical_files_load_and_save_byte_for_byte() {
    for path in item_files() {
        let bytes = std::fs::read(&path).unwrap();
        let loaded = Item::from_slice(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(loaded.status, VersionStatus::Current);
        let saved = loaded.item.to_canonical_string();
        // `OPAL_BLESS=1` rewrites them in canonical form (for new starters).
        if std::env::var_os("OPAL_BLESS").is_some() {
            std::fs::write(&path, &saved).unwrap();
            continue;
        }
        assert_eq!(
            saved,
            String::from_utf8(bytes).unwrap(),
            "{} is not canonical",
            path.display()
        );
    }
    for path in manifest_files() {
        let bytes = std::fs::read(&path).unwrap();
        let loaded = LibraryManifest::from_slice(&bytes).unwrap();
        assert_eq!(
            loaded.manifest.to_canonical_bytes(),
            bytes,
            "{}",
            path.display()
        );
    }
}

#[test]
fn files_match_the_json_schema() {
    let schemas = Schemas::load();
    let items = item_files();
    assert!(items.len() >= 6, "examples are missing");
    for path in items {
        let text = std::fs::read_to_string(&path).unwrap();
        schemas
            .check_item(&text)
            .unwrap_or_else(|e| panic!("{} does not match the schema:\n{e}", path.display()));
    }
    for path in manifest_files() {
        let text = std::fs::read_to_string(&path).unwrap();
        schemas
            .check_manifest(&text)
            .unwrap_or_else(|e| panic!("{} does not match the schema:\n{e}", path.display()));
    }
}

#[test]
fn the_schema_rejects_what_it_should() {
    let schemas = Schemas::load();
    let base: Value = serde_json::from_slice(
        &std::fs::read(repo().join("schemas/examples/amazing-grace.opal")).unwrap(),
    )
    .unwrap();
    let broken = |pointer: &str, value: Value| {
        let mut doc = base.clone();
        *doc.pointer_mut(pointer).unwrap() = value;
        schemas.check_item(&doc.to_string())
    };
    assert!(broken("/kind", json!("hologram")).is_err());
    assert!(broken("/id", json!("not-a-uuid")).is_err());
    assert!(broken("/core/key", json!("H")).is_err());
    assert!(broken("/created", json!("yesterday")).is_err());
    assert!(broken("/content/sections/0/type", json!("rap")).is_err());
    assert!(
        broken(
            "/content/sections/0/slides/1/1/1",
            json!({"chord": "D", "text": "x"})
        )
        .is_err()
    );
    assert!(broken("/content/sections/0/slides/1/1", json!([])).is_err());
    assert!(broken("/content/variations/1/languages", json!(["en", "es", "fr"])).is_err());
    assert!(broken("/styleFallbacks", json!({"x": {"name": "X"}})).is_err());
    assert!(broken("/metadata", json!({"campus": "North"})).is_err());
}

#[test]
fn the_examples_have_no_problems() {
    for path in example_items() {
        let item = Item::from_slice(&std::fs::read(&path).unwrap())
            .unwrap()
            .item;
        let issues = validate_item(&item);
        assert!(issues.is_empty(), "{}: {issues:#?}", path.display());
    }
    let manifest = LibraryManifest::from_slice(
        &std::fs::read(repo().join("schemas/examples/library.opal-library")).unwrap(),
    )
    .unwrap()
    .manifest;
    assert_eq!(validate_manifest(&manifest), []);
}

#[test]
fn non_canonical_input_is_accepted_and_written_canonically() {
    let canonical = std::fs::read(repo().join("schemas/examples/amazing-grace.opal")).unwrap();
    // serde_json's own output sorts keys and puts everything on one line.
    let value: Value = serde_json::from_slice(&canonical).unwrap();
    let mut messy = b"\xEF\xBB\xBF".to_vec();
    messy.extend(
        serde_json::to_string(&value)
            .unwrap()
            .replace("{\"", "{\r\n\t\"")
            .into_bytes(),
    );
    let messy = String::from_utf8(messy)
        .unwrap()
        .replace(
            "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10",
            "0193B6C2-6D1E-7C55-9A0E-2F4D9C1B7A10",
        )
        .replace("\"tempo\":72", "\"tempo\":72.0");
    let loaded = Item::from_slice(messy.as_bytes()).unwrap();
    assert_eq!(loaded.item.to_canonical_bytes(), canonical);
}

#[test]
fn missing_envelope_fields_are_filled_in() {
    let loaded = Item::from_slice(
        br#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7b10","kind":"slides","title":"Bare"}"#,
    )
    .unwrap();
    let text = loaded.item.to_canonical_string();
    assert!(text.contains(
        "\"core\": {},\n  \"metadata\": {},\n  \"content\": {\n    \"sections\": []\n  },"
    ));
    assert!(text.ends_with("\"styleFallbacks\": {},\n  \"assets\": []\n}\n"));
    assert_eq!(
        Item::from_slice(text.as_bytes())
            .unwrap()
            .item
            .to_canonical_string(),
        text
    );
}

#[test]
fn unknown_fields_are_kept_at_every_level() {
    let bytes = std::fs::read(fixtures().join("unknown-fields.opal")).unwrap();
    let item = Item::from_slice(&bytes).unwrap().item;
    assert!(item.extra.contains_key("x-envelope") && item.extra.contains_key("x-after"));
    let Body::Song { core, content } = &item.body else {
        panic!("not a song")
    };
    assert!(core.extra.contains_key("x-core"));
    assert!(core.authors[0].extra.contains_key("x-author"));
    assert!(core.songbooks[0].extra.contains_key("x-book"));
    assert!(content.extra.contains_key("x-content"));
    assert!(content.sections[0].extra.contains_key("x-section"));
    assert_eq!(content.sections[1].extra.get("x-later"), Some(&Value::Null));
    let opal_model::Line::Runs(runs) = &content.sections[0].slides[0][1] else {
        panic!("not runs")
    };
    assert!(runs[0].extra.contains_key("x-run") && runs[0].extra.contains_key("glow"));
    assert!(runs[1].extra.contains_key("x-chord"));
    let variation = &content.variations[0];
    assert!(variation.extra.contains_key("x-variation"));
    assert!(
        variation
            .overrides
            .values()
            .next()
            .unwrap()
            .extra
            .contains_key("x-override")
    );
    let translation = content
        .translations
        .values()
        .next()
        .unwrap()
        .values()
        .next()
        .unwrap();
    assert!(translation.extra.contains_key("x-translation"));
    let theme = item.theme.as_ref().unwrap();
    assert!(theme.extra.contains_key("x-theme") && theme.overrides.layers.contains_key("title"));
    let fallback = item.style_fallbacks.values().next().unwrap();
    assert!(fallback.extra.contains_key("glow") && fallback.extra.contains_key("x-fallback"));

    let style =
        Item::from_slice(&std::fs::read(fixtures().join("unknown-fields-style.opal")).unwrap())
            .unwrap()
            .item;
    let Body::Style { core, content } = &style.body else {
        panic!("not a style")
    };
    assert!(core.contains_key("x-core") && content.extra.contains_key("x-content"));
    assert!(content.marks.extra.contains_key("glow"));
    assert!(style.extra.contains_key("x-envelope"));

    let manifest = LibraryManifest::from_slice(
        &std::fs::read(fixtures().join("unknown-fields.opal-library")).unwrap(),
    )
    .unwrap()
    .manifest;
    assert!(manifest.extra.contains_key("x-manifest"));
    assert!(manifest.fields[0].extra.contains_key("x-field"));
}

#[test]
fn unknown_keys_are_written_after_known_ones_in_code_point_order() {
    let item = Item::from_slice(
        r#"{"zz":1,"format":"opal-item","b-":2,"version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7b11",
            "kind":"slides","title":"Order","B":3,"content":{"sections":[],"é":4,"a":5}}"#
            .as_bytes(),
    )
    .unwrap()
    .item;
    let text = item.to_canonical_string();
    let position = |needle: &str| {
        text.find(needle)
            .unwrap_or_else(|| panic!("{needle} missing"))
    };
    assert!(position("\"assets\"") < position("\"B\""));
    assert!(position("\"B\"") < position("\"b-\""));
    assert!(position("\"b-\"") < position("\"zz\""));
    assert!(position("\"sections\"") < position("\"a\": 5"));
    assert!(position("\"a\": 5") < position("\"é\": 4"));
}

#[test]
fn kinds_not_modelled_yet_round_trip() {
    let text = r#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7b12",
        "kind":"hologram","title":"From the future","core":{"projector":"3d"},
        "content":{"frames":[{"z":1,"a":[1.25,{"q":null}]}]},"styleFallbacks":{
        "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11":{"name":"Emphasis","i":true}}}"#;
    let item = Item::from_slice(text.as_bytes()).unwrap().item;
    assert_eq!(item.kind(), Kind::Unknown("hologram".into()));
    assert!(matches!(item.body, Body::Opaque { .. }));
    let saved = item.to_canonical_string();
    let again = Item::from_slice(saved.as_bytes()).unwrap().item;
    assert_eq!(again, item);
    assert_eq!(again.to_canonical_string(), saved);
    // Its style snapshots are kept: Opal cannot tell which styles it uses.
    let mut refreshed = item.clone();
    assert!(!opal_model::style::refresh_style_fallbacks(
        &mut refreshed,
        &opal_model::style::NoStyles
    ));
    assert_eq!(refreshed, item);
    let value: Value = serde_json::from_str(&saved).unwrap();
    let original: Value = serde_json::from_str(text).unwrap();
    assert_eq!(value["content"], original["content"]);
    assert_eq!(value["core"], original["core"]);
}

#[test]
fn newer_files_open_read_only_and_keep_their_version() {
    let text = r#"{"format":"opal-item","version":7,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7b13",
        "kind":"slides","title":"Newer","x-new":true,"content":{"sections":[],"layout":"grid"}}"#;
    let loaded = Item::from_slice(text.as_bytes()).unwrap();
    assert_eq!(loaded.status, VersionStatus::Newer { version: 7 });
    assert!(loaded.is_read_only());
    assert_eq!(loaded.item.version, 7);
    assert!(
        loaded
            .item
            .to_canonical_string()
            .contains("\"version\": 7,")
    );

    let incompatible = r#"{"format":"opal-item","version":2,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7b13",
        "kind":"song","title":"Newer","content":{"sections":"now an object"}}"#;
    assert_eq!(
        Item::from_slice(incompatible.as_bytes()).unwrap_err(),
        LoadError::TooNew { version: 2 }
    );
}

#[test]
fn load_errors_say_what_and_where() {
    let error = Item::from_slice(b"{\n  \"format\": \"opal-item\",\n  oops\n}").unwrap_err();
    assert!(
        matches!(error, LoadError::NotJson { line: 3, .. }),
        "{error:?}"
    );
    assert_eq!(error.fluent_id(), "library-load-not-json");

    let error = Item::from_slice(br#"{"format":"opal-library","version":1}"#).unwrap_err();
    assert_eq!(
        error,
        LoadError::WrongFormat {
            expected: "opal-item",
            found: Some("opal-library".into())
        }
    );
    assert!(matches!(
        Item::from_slice(b"[]").unwrap_err(),
        LoadError::WrongFormat { found: None, .. }
    ));
    assert_eq!(
        Item::from_slice(br#"{"format":"opal-item"}"#).unwrap_err(),
        LoadError::MissingVersion
    );

    let error = Item::from_slice(
        br#"{"format":"opal-item","version":1,"id":"0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7b14","kind":"song",
            "title":"T","content":{"sections":[{"id":"v1","type":"verse","slides":[["ok", 7]]}]}}"#,
    )
    .unwrap_err();
    let LoadError::Invalid { path, .. } = &error else {
        panic!("{error:?}")
    };
    assert_eq!(path, "/content/sections/0/slides/0/1");

    let error =
        Item::from_slice(br#"{"format":"opal-item","version":1,"id":"nope","kind":"song"}"#)
            .unwrap_err();
    assert!(
        matches!(&error, LoadError::Invalid { path, .. } if path == "/id"),
        "{error:?}"
    );
}

#[test]
fn new_items_get_version_7_ids() {
    let item = Item::new(
        ItemId::generate(),
        "New",
        Body::Slides {
            core: opal_model::Extra::new(),
            content: opal_model::LyricContent::default(),
        },
    );
    assert_eq!(item.id.as_uuid().get_version_num(), 7);
    let schemas = Schemas::load();
    schemas.check_item(&item.to_canonical_string()).unwrap();
}

#[test]
fn starter_themes_are_valid_themes_with_their_own_ids() {
    use opal_model::theme::starters::{FILES, STARTER_KEY, starters};
    let all = starters();
    assert_eq!(all.len(), FILES.len());
    let mut ids: Vec<ItemId> = all.iter().map(|item| item.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all.len(), "starter themes share an id");
    for item in &all {
        assert_eq!(item.kind(), Kind::Theme, "{}", item.title);
        assert_eq!(
            item.metadata.get(STARTER_KEY),
            Some(&json!(true)),
            "{}",
            item.title
        );
        assert!(item.assets.is_empty(), "{} needs assets", item.title);
        let errors: Vec<_> = validate_item(item)
            .into_iter()
            .filter(|issue| issue.problem.severity() == opal_model::validate::Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{}: {errors:?}", item.title);
    }
    assert_eq!(opal_model::theme::default_starter().title, "Evening");
}

/// Relative luminance (WCAG 2) of an sRGB colour.
fn luminance(c: opal_model::theme::Colour) -> f64 {
    let channel = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.0722f64.mul_add(
        channel(c.b),
        0.2126f64.mul_add(channel(c.r), 0.7152 * channel(c.g)),
    )
}

fn contrast(a: opal_model::theme::Colour, b: opal_model::theme::Colour) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn starter_text_passes_4_5_to_1_on_every_part_of_its_background() {
    use opal_model::item::Body;
    use opal_model::theme::Colour;
    for item in opal_model::theme::starters() {
        let Body::Theme { content, .. } = &item.body else {
            continue;
        };
        if content.palette.is_none() {
            continue; // Lower Third draws its words on its own band.
        }
        let applied = content.with_palette_applied();
        let value = serde_json::to_value(applied.as_ref()).unwrap();
        // The backgrounds: the canvas colour and every stop of the shared
        // layers' fills (a gradient's lightest and darkest points).
        let mut backgrounds: Vec<Colour> = applied
            .background
            .iter()
            .filter_map(|c| Colour::parse(c))
            .collect();
        for layer in value["layers"].as_array().into_iter().flatten() {
            let fill = &layer["fill"];
            if let Some(hex) = fill.as_str() {
                backgrounds.extend(Colour::parse(hex));
            }
            for stop in fill["stops"].as_array().into_iter().flatten() {
                backgrounds.extend(stop["color"].as_str().and_then(Colour::parse));
            }
        }
        // The text colours: every `color` outside the shared layers.
        let mut texts = Vec::new();
        collect_colours(&value["format"], &mut texts);
        collect_colours(&value["masters"], &mut texts);
        collect_colours(&value["bible"], &mut texts);
        collect_colours(&value["song"], &mut texts);
        assert!(
            !texts.is_empty() && !backgrounds.is_empty(),
            "{}",
            item.title
        );
        for text in &texts {
            for background in &backgrounds {
                let ratio = contrast(*text, *background);
                assert!(
                    ratio >= 4.5,
                    "{}: {text} on {background} is {ratio:.2}:1",
                    item.title
                );
            }
        }
    }
}

fn collect_colours(value: &serde_json::Value, out: &mut Vec<opal_model::theme::Colour>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                // Shadows sit under the words, not beside them.
                if key == "shadow" {
                    continue;
                }
                if key == "color" {
                    out.extend(child.as_str().and_then(opal_model::theme::Colour::parse));
                } else {
                    collect_colours(child, out);
                }
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|i| collect_colours(i, out)),
        _ => {}
    }
}

#[test]
fn starter_styles_are_valid_styles_with_their_own_ids() {
    use opal_model::style::starters::{FILES, starters};
    let all = starters();
    assert_eq!(all.len(), FILES.len());
    let mut ids: Vec<ItemId> = all.iter().map(|item| item.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all.len(), "starter styles share an id");
    for item in &all {
        assert_eq!(item.kind(), Kind::Style, "{}", item.title);
        let errors: Vec<_> = validate_item(item)
            .into_iter()
            .filter(|issue| issue.problem.severity() == opal_model::validate::Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{}: {errors:?}", item.title);
    }
}
