//! OpenLyrics export: what Opal writes reads back the same.

use opal_import::openlyrics_export::{export, file_name};
use opal_import::{Ids, Importer, TextFormat};
use opal_model::style::NoStyles;
use opal_model::{Body, Item};

const APP: &str = "Opal Presenter test";

fn import(xml: &[u8]) -> Item {
    let mut importer = Importer::new(Ids::sequential());
    let out = importer.import_bytes(TextFormat::OpenLyrics, xml, "song.xml");
    assert!(out.skipped.is_empty(), "{:?}", out.skipped);
    assert_eq!(out.items.len(), 1);
    out.items.into_iter().next().unwrap().item
}

/// Exports `item` and imports the result.
fn round_trip(item: &Item) -> (String, Item) {
    let xml = export(item, &NoStyles, APP).expect("a song exports");
    roxmltree::Document::parse(&xml).expect("the export is well-formed XML");
    let back = import(xml.as_bytes());
    (xml, back)
}

/// The parts of an item OpenLyrics carries.
fn comparable(item: &Item) -> serde_json::Value {
    let mut value: serde_json::Value = serde_json::from_slice(&item.to_canonical_bytes()).unwrap();
    let object = value.as_object_mut().unwrap();
    for key in ["id", "modified", "created"] {
        object.remove(key);
    }
    if let Some(metadata) = object.get_mut("metadata").and_then(|m| m.as_object_mut()) {
        metadata.remove("opal.import:source");
        metadata.remove("opal.import:modified");
    }
    value
}

#[test]
fn an_imported_song_exports_and_imports_the_same() {
    let fixture = include_bytes!("fixtures/openlyrics/amazing-grace.xml");
    let first = import(fixture);
    let (xml, second) = round_trip(&first);
    assert!(xml.contains("version=\"0.9\""));
    assert!(xml.contains("<chord root=\"G\" structure=\"dom7\"/>"));
    assert_eq!(comparable(&second), comparable(&first), "{xml}");
}

const SONG: &str = r##"{
  "format": "opal-item",
  "version": 1,
  "id": "00000000-0000-7000-8000-000000000009",
  "kind": "song",
  "title": "Test & Song",
  "notes": "First note.\n\nSecond note.",
  "core": {
    "alternateTitles": ["Another <name>"],
    "authors": [
      {"name": "Ann Writer", "role": "words-and-music"},
      {"name": "Tom Translator", "role": "translation"},
      {"name": "Someone"}
    ],
    "copyright": "© 2026 Test",
    "ccli": "1234567",
    "key": "D",
    "tempo": 96,
    "songbooks": [{"name": "Book", "entry": "12a"}, {"name": "Other Book"}],
    "topics": ["Grace", "Hope"]
  },
  "content": {
    "language": "en",
    "sections": [
      {"id": "v1", "type": "verse", "label": "Verse 1", "slides": [
        ["[D]Line [Am7]one with [D/F#]chords", "Line [Gsus]two"],
        ["Second slide", {"break": "optional"}, "after the break"]
      ]},
      {"id": "c", "type": "chorus", "label": "Chorus", "slides": [
        [[{"text": "Bold ", "b": true}, {"text": "red", "color": "#FF0000"}, {"text": " big", "size": 1.5},
          {"text": " caps", "caps": "all"}, {"text": " small", "caps": "small"},
          {"text": " font", "font": "Gentium Book"}, {"text": " lit", "highlight": "#FFFF00"},
          {"text": " it", "i": true, "u": true}, {"text": " x", "sup": true}, {"text": "2", "sub": true},
          {"text": " gone", "s": true}]]
      ]},
      {"id": "b1", "type": "bridge", "label": "Bridge", "slides": [["A bridge"]]},
      {"id": "s1", "type": "instrumental", "label": "Instrumental", "slides": [["[G] [C] [D]"]]}
    ],
    "variations": [
      {"id": "default", "name": "Default", "order": ["v1", "c", "b1", "s1", "c"]}
    ],
    "translations": {
      "es": {"v1": {"slides": [["Primera línea"]]}, "c": {"slides": [["Coro"]]}}
    }
  },
  "styleFallbacks": {},
  "assets": []
}"##;

#[test]
fn every_field_openlyrics_has_comes_back() {
    let song = Item::from_slice(SONG.as_bytes()).unwrap().item;
    let (xml, back) = round_trip(&song);
    assert!(xml.contains("<title lang=\"en\" original=\"true\">Test &amp; Song</title>"));
    assert!(xml.contains("<chord name=\"Gsus\"/>"), "{xml}");
    assert!(xml.contains("<lines break=\"optional\">"), "{xml}");
    assert!(xml.contains("<instrument name=\"s1\">"), "{xml}");
    assert!(
        xml.contains("<verseOrder>v1 c b1 s1 c</verseOrder>"),
        "{xml}"
    );
    let Body::Song { core, content } = &back.body else {
        panic!("not a song");
    };
    let Body::Song {
        core: core_before,
        content: content_before,
    } = &song.body
    else {
        unreachable!();
    };
    assert_eq!(back.title, song.title);
    assert_eq!(back.notes, song.notes);
    assert_eq!(core, core_before);
    assert_eq!(content.language, content_before.language);
    assert_eq!(content.translations, content_before.translations);
    assert_eq!(content.variations, content_before.variations);
    for (section, before) in content.sections.iter().zip(&content_before.sections) {
        assert_eq!(section.id, before.id);
        assert_eq!(section.section_type, before.section_type);
        assert_eq!(section.slides, before.slides, "{xml}");
    }
    assert_eq!(content.sections.len(), content_before.sections.len());
}

#[test]
fn names_avoid_characters_file_systems_refuse() {
    let song = Item::from_slice(SONG.as_bytes()).unwrap().item;
    assert_eq!(
        file_name(&song),
        "Test & Song (Ann Writer, Tom Translator, Someone).xml"
    );
    let mut odd = song;
    odd.title = "What? A/B: \"test\"".into();
    if let Body::Song { core, .. } = &mut odd.body {
        core.authors.clear();
    }
    assert_eq!(file_name(&odd), "What A B test.xml");
}

#[test]
fn other_kinds_are_not_exported() {
    let theme = Item::new(
        opal_model::ItemId::parse("00000000-0000-7000-8000-000000000001").unwrap(),
        "A theme",
        Body::Theme {
            core: opal_model::Extra::new(),
            content: Box::default(),
        },
    );
    assert!(export(&theme, &NoStyles, APP).is_none());
}
