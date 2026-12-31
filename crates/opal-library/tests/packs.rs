//! `.opal-pack`: exporting, importing with choices, and refusing unsafe
//! archives (with fuzz-style tests of the reader and item loading).

use crate::support;

use std::io::Write as _;

use opal_library::{
    Clash, ImportChoices, ItemChoice, LibraryError, PackError, PackLimits, PackReader, StyleChoice,
};
use opal_model::service::{PassageRef, ServiceContent, ServiceCore, ServiceEntry};
use opal_model::theme::edit::{Background, BackgroundKind, set_background};
use opal_model::theme::{LibraryThemes, ThemeLevel};
use opal_model::{Body, Item, ItemId, Kind, ThemeRef};
use proptest::prelude::*;
use support::{Fixture, song};
use zip::write::SimpleFileOptions;

const EMPHASIS: &[u8] = include_bytes!("../../../schemas/examples/emphasis.opal");
const BE_THOU: &[u8] = include_bytes!("../../../schemas/examples/be-thou-my-vision.opal");
const LIGHT: &[u8] = include_bytes!("../../../schemas/examples/opal-light.opal");
const DARK: &[u8] = include_bytes!("../../../schemas/examples/opal-dark.opal");

fn emphasis_id() -> ItemId {
    "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11".parse().unwrap()
}

/// A library with a style, a song using it and a picture, and a pack of
/// the song.
fn exported(name: &str) -> (Fixture, std::path::PathBuf, Item) {
    let fixture = Fixture::new(name);
    let mut library = fixture.create();
    fixture.write("styles/emphasis.opal", EMPHASIS);
    library.rescan();
    let picture = fixture.dir.path().join("picture.jpg");
    std::fs::write(&picture, b"a picture of a sunrise").unwrap();
    let stored = library.add_asset(&picture).unwrap();
    let mut item = Item::from_slice(BE_THOU).unwrap().item;
    item.add_asset(&stored.asset);
    library.save_item(item.clone()).unwrap();
    let pack = fixture.dir.path().join("be-thou.opal-pack");
    let report = library.export_pack(&[item.id], &pack).unwrap();
    // The song, and the style it uses (the other style it mentions is not
    // in the library).
    assert_eq!((report.items, report.assets), (2, 1));
    (fixture, pack, library.read_item(&item.id).unwrap().item)
}

#[test]
fn exports_items_with_their_styles_and_assets() {
    let (_fixture, pack, item) = exported("export");
    let reader = PackReader::open(&pack, PackLimits::default()).unwrap();
    assert_eq!(reader.manifest.format, "opal-pack");
    assert_eq!(
        reader.items[0].id, item.id,
        "the item asked for comes first"
    );
    assert_eq!(reader.items[1].id, emphasis_id());
    assert_eq!(reader.asset_hashes().len(), 1);
}

#[test]
fn imports_into_another_library_and_undo_takes_it_out() {
    let (_source, pack, item) = exported("import-source");
    let fixture = Fixture::new("import");
    let mut library = fixture.create();
    let preview = library.inspect_pack(&pack, PackLimits::default()).unwrap();
    assert_eq!(preview.items.len(), 2);
    assert!(preview.items.iter().all(|i| i.clash == Clash::None));
    assert_eq!((preview.assets, preview.new_assets), (1, 1));

    let (outcome, report) = library
        .import_pack(&pack, &ImportChoices::default(), PackLimits::default())
        .unwrap();
    assert_eq!((report.added, report.new_assets), (2, 1));
    assert_eq!(
        library.read_item(&item.id).unwrap().item.title,
        "Be Thou My Vision"
    );
    assert!(library.entry(&emphasis_id()).is_some());
    // The picture goes in the song's own folder, under the name it had.
    assert!(
        fixture
            .file("songs/be-thou-my-vision.opal.files/picture.jpg")
            .exists()
    );

    // Importing the same pack again: identical items are skipped.
    let preview = library.inspect_pack(&pack, PackLimits::default()).unwrap();
    assert!(matches!(
        preview.items[0].clash,
        Clash::SameId {
            identical: true,
            default: ItemChoice::Skip,
            ..
        }
    ));
    let (again, report) = library
        .import_pack(&pack, &ImportChoices::default(), PackLimits::default())
        .unwrap();
    assert_eq!((report.added, report.skipped), (0, 2));
    assert!(again.edits.is_empty());

    library.undo(&outcome.edits).unwrap();
    assert!(library.is_empty());
}

#[test]
fn same_id_items_become_copies_or_updates() {
    let (fixture, pack, item) = exported("same-id");
    let (mut library, _) = fixture.open();
    // Change the library's copy so the pack's differs.
    let mut ours = item.clone();
    ours.title = "Be Thou My Vision (ours)".into();
    library.save_item(ours).unwrap();

    let preview = library.inspect_pack(&pack, PackLimits::default()).unwrap();
    assert!(matches!(
        &preview.items[0].clash,
        Clash::SameId { identical: false, default: ItemChoice::Copy, title } if title.ends_with("(ours)")
    ));
    // The default makes a copy with a new id.
    let (_, report) = library
        .import_pack(&pack, &ImportChoices::default(), PackLimits::default())
        .unwrap();
    assert_eq!(report.added, 1);
    assert_eq!(library.len(), 3);

    // Update replaces ours.
    let mut choices = ImportChoices::default();
    choices.items.insert(item.id, ItemChoice::Update);
    let (_, report) = library
        .import_pack(&pack, &choices, PackLimits::default())
        .unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(
        library.read_item(&item.id).unwrap().item.title,
        "Be Thou My Vision"
    );
    assert_eq!(library.len(), 3);
}

/// A library with its own style called "Emphasis" (another id).
fn with_own_emphasis(name: &str, bold: bool) -> (Fixture, opal_library::Library, ItemId) {
    let fixture = Fixture::new(name);
    let mut library = fixture.create();
    let mut style = Item::from_slice(EMPHASIS).unwrap().item;
    style.id = ItemId::generate();
    if bold && let Body::Style { content, .. } = &mut style.body {
        content.marks.marks.b = Some(true);
    }
    let id = style.id;
    library.save_item(style).unwrap();
    (fixture, library, id)
}

fn style_ids_used(library: &opal_library::Library, id: &ItemId) -> Vec<ItemId> {
    library
        .read_item(id)
        .unwrap()
        .item
        .styles_used()
        .unwrap()
        .into_iter()
        .collect()
}

#[test]
fn a_style_with_the_same_look_maps_to_the_librarys() {
    let (_source, pack, item) = exported("map-source");
    let (_fixture, mut library, mine) = with_own_emphasis("map", false);
    let preview = library.inspect_pack(&pack, PackLimits::default()).unwrap();
    assert_eq!(
        preview.items[1].clash,
        Clash::StyleName {
            style: mine,
            identical: true,
            default: StyleChoice::MapToMine
        }
    );
    library
        .import_pack(&pack, &ImportChoices::default(), PackLimits::default())
        .unwrap();
    assert!(
        library.entry(&emphasis_id()).is_none(),
        "theirs was not imported"
    );
    assert!(style_ids_used(&library, &item.id).contains(&mine));
}

#[test]
fn a_different_style_with_the_same_name_can_be_kept_or_used() {
    let (_source, pack, item) = exported("styles-source");
    // Different marks: the default keeps both.
    let (_fixture, mut library, mine) = with_own_emphasis("keep-both", true);
    let preview = library.inspect_pack(&pack, PackLimits::default()).unwrap();
    assert!(matches!(
        preview.items[1].clash,
        Clash::StyleName {
            identical: false,
            default: StyleChoice::KeepBoth,
            ..
        }
    ));
    library
        .import_pack(&pack, &ImportChoices::default(), PackLimits::default())
        .unwrap();
    assert!(library.entry(&emphasis_id()).is_some());
    assert!(style_ids_used(&library, &item.id).contains(&emphasis_id()));

    // Use theirs: my style takes their look and the song uses mine.
    let (_fixture, mut library, mine2) = with_own_emphasis("use-theirs", true);
    let mut choices = ImportChoices::default();
    choices.styles.insert(emphasis_id(), StyleChoice::UseTheirs);
    library
        .import_pack(&pack, &choices, PackLimits::default())
        .unwrap();
    assert!(library.entry(&emphasis_id()).is_none());
    assert!(style_ids_used(&library, &item.id).contains(&mine2));
    let updated = library.read_item(&mine2).unwrap().item;
    let Body::Style { content, .. } = &updated.body else {
        panic!("a style");
    };
    assert_eq!(content.marks.marks.b, None);
    assert_ne!(mine, mine2);
}

/// Builds a zip from (name, bytes) entries.
fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const MANIFEST: &[u8] = br#"{"format": "opal-pack", "version": 1, "items": []}"#;

fn read(bytes: Vec<u8>, limits: PackLimits) -> Result<usize, PackError> {
    PackReader::from_bytes(bytes, limits).map(|reader| reader.items.len())
}

#[test]
fn unsafe_and_oversized_archives_are_refused() {
    let item = song("Safe", "words").to_canonical_bytes();
    let limits = PackLimits::default();
    assert_eq!(
        read(
            zip_of(&[("manifest.json", MANIFEST), ("items/a.opal", &item)]),
            limits
        ),
        Ok(1)
    );

    for name in [
        "../evil.opal",
        "items/../../evil.opal",
        "/etc/evil.opal",
        "C:/evil.opal",
        "items\\evil.opal",
        "items//evil.opal",
        "./items/evil.opal",
    ] {
        let result = read(
            zip_of(&[("manifest.json", MANIFEST), (name, &item)]),
            limits,
        );
        assert!(
            matches!(
                result,
                Err(PackError::UnsafeName(_) | PackError::NotAPack(_))
            ),
            "{name}: {result:?}"
        );
    }
    assert!(matches!(
        read(
            zip_of(&[
                ("manifest.json", MANIFEST),
                ("items/A.opal", &item),
                ("items/a.opal", &item)
            ]),
            limits
        ),
        Err(PackError::Duplicate(_))
    ));
    let small = PackLimits {
        entries: 2,
        ..limits
    };
    assert!(matches!(
        read(
            zip_of(&[
                ("manifest.json", MANIFEST),
                ("items/a.opal", &item),
                ("items/b.opal", &item)
            ]),
            small
        ),
        Err(PackError::TooBig(_))
    ));
    let tiny = PackLimits {
        total: 100,
        ..limits
    };
    let zeros = vec![0_u8; 10_000];
    assert!(matches!(
        read(
            zip_of(&[("manifest.json", MANIFEST), ("items/a.opal", &zeros)]),
            tiny
        ),
        Err(PackError::TooBig(_))
    ));
    assert!(matches!(
        read(b"not a zip".to_vec(), limits),
        Err(PackError::NotAPack(_))
    ));
    assert!(matches!(
        read(zip_of(&[("items/a.opal", &item)]), limits),
        Err(PackError::Manifest(_))
    ));
    assert!(matches!(
        read(
            zip_of(&[(
                "manifest.json",
                br#"{"format": "opal-pack", "version": 9, "items": []}"#
            )]),
            limits
        ),
        Err(PackError::TooNew(9))
    ));
    assert!(matches!(
        read(
            zip_of(&[("manifest.json", MANIFEST), ("items/a.opal", b"{ broken")]),
            limits
        ),
        Err(PackError::Item { .. })
    ));
}

#[test]
fn an_entry_that_lies_about_its_size_is_cut_off() {
    // Highly compressible data, declared small: the reader counts what it
    // actually reads.
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let deflated =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("manifest.json", deflated).unwrap();
    let mut manifest = MANIFEST.to_vec();
    manifest.extend(std::iter::repeat_n(b' ', 2 * 1024 * 1024));
    zip.write_all(&manifest).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    assert!(bytes.len() < 100_000, "it compresses well");
    assert!(matches!(
        read(bytes, PackLimits::default()),
        Err(PackError::TooBig(_))
    ));
}

#[test]
fn assets_that_do_not_match_their_hash_are_refused() {
    let fixture = Fixture::new("bad-asset");
    let mut library = fixture.create();
    let hash = blake3::hash(b"the real picture").to_hex().to_string();
    let mut item = song("Uses a picture", "words");
    item.add_asset_at(&opal_model::AssetRef::blake3(&hash), "songs/picture.jpg");
    let manifest = format!(
        r#"{{"format": "opal-pack", "version": 1, "items": [{{"id": "{}", "kind": "song", "title": "x"}}]}}"#,
        item.id
    );
    let bytes = zip_of(&[
        ("manifest.json", manifest.as_bytes()),
        (
            &format!("items/{}.opal", item.id),
            &item.to_canonical_bytes(),
        ),
        (&format!("assets/{hash}.jpg"), b"something else"),
    ]);
    let pack = fixture.dir.path().join("bad.opal-pack");
    std::fs::write(&pack, bytes).unwrap();
    let result = library.import_pack(&pack, &ImportChoices::default(), PackLimits::default());
    assert!(
        matches!(result, Err(LibraryError::Pack(PackError::Asset(_)))),
        "{result:?}"
    );
    assert!(library.is_empty());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    /// Any bytes at all: the reader refuses or reads, never panics.
    #[test]
    fn the_reader_never_panics_on_random_bytes(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let _ = read(bytes, PackLimits::default());
    }

    /// A real pack with bytes changed: still no panic.
    #[test]
    fn the_reader_never_panics_on_damaged_packs(
        changes in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..16),
    ) {
        let item = song("Fuzz", "words").to_canonical_bytes();
        let mut bytes = zip_of(&[("manifest.json", MANIFEST), ("items/a.opal", &item), ("assets/x.bin", b"data")]);
        for (index, value) in changes {
            let at = index.index(bytes.len());
            bytes[at] = value;
        }
        let _ = read(bytes, PackLimits::default());
    }

    /// Item loading with an example file's bytes changed: errors, not
    /// panics.
    #[test]
    fn item_loading_never_panics_on_damaged_files(
        changes in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..8),
        cut in any::<prop::sample::Index>(),
    ) {
        let mut bytes = BE_THOU.to_vec();
        for (index, value) in changes {
            let at = index.index(bytes.len());
            bytes[at] = value;
        }
        let _ = Item::from_slice(&bytes);
        let _ = Item::from_slice(&bytes[..cut.index(bytes.len())]);
    }
}

/// A service and the song it holds, in a service file; `other` has the
/// song already, changed, and keeps its own; a song it lacks is added.
#[test]
fn a_service_file_brings_only_what_the_library_lacks() {
    let source = Fixture::new("service-source");
    let mut library = source.create();
    let hymn = song("Be Thou My Vision", "Be thou my vision");
    library.save_item(hymn.clone()).unwrap();
    let mut content = ServiceContent::default();
    content.entries.push(ServiceEntry::of_item("e1", &hymn));
    let service = Item::new(
        ItemId::generate(),
        "Sunday",
        Body::Service {
            core: ServiceCore::default(),
            content,
        },
    );
    let file = source.dir.path().join("Sunday.opal-service");
    let report = library
        .write_service_file(&service, &file, false, ThemeLevel::Item)
        .unwrap();
    assert_eq!(report.items, 2);
    assert!(
        library
            .write_service_file(&hymn, &file, false, ThemeLevel::Item)
            .is_err()
    );

    let destination = Fixture::new("service-destination");
    let mut other = destination.create();
    let mut theirs = hymn.clone();
    theirs.title = "Be Thou My Vision (ours)".into();
    other.save_item(theirs).unwrap();
    let opened = other
        .open_service_file(&file, PackLimits::default())
        .unwrap();
    assert_eq!(opened.report.added, 0, "the library has the song");
    assert!(!opened.without_media);
    let entry = opened.service.body.service().unwrap().entries[0]
        .item
        .unwrap();
    assert_eq!(entry, hymn.id);
    assert_eq!(
        other.read_item(&entry).unwrap().item.title,
        "Be Thou My Vision (ours)",
        "the library's own stays as it is"
    );
    // A library that lacks it gains it; the service is never saved there.
    let fresh = Fixture::new("service-fresh");
    let mut empty = fresh.create();
    let opened = empty
        .open_service_file(&file, PackLimits::default())
        .unwrap();
    assert_eq!(opened.report.added, 1);
    assert_eq!(
        empty.read_item(&hymn.id).unwrap().item.title,
        "Be Thou My Vision"
    );
    assert!(empty.read_item(&service.id).is_err());
    // A pack is not a service file.
    let pack = source.dir.path().join("songs.opal-pack");
    library.export_pack(&[hymn.id], &pack).unwrap();
    assert!(
        empty
            .open_service_file(&pack, PackLimits::default())
            .is_err()
    );
}

/// A passage's carried words name their Bible; a library with a Bible of
/// that name (under another id) shows the passage from its own.
#[test]
fn a_passage_uses_the_librarys_own_bible_by_name() {
    use opal_model::service::CarriedBible;

    let source = Fixture::new("passage-source");
    let library = source.create();
    let mut info = serde_json::Map::new();
    info.insert("name".into(), "World English Bible".into());
    let passage = PassageRef {
        bible: "web-2".into(),
        reference: "John 3:16".into(),
        carried: vec![CarriedBible {
            bible: "web-2".into(),
            info,
            ..CarriedBible::default()
        }],
        ..PassageRef::default()
    };
    let mut content = ServiceContent::default();
    content
        .entries
        .push(ServiceEntry::of_passage("e1", passage, "John 3:16"));
    let service = Item::new(
        ItemId::generate(),
        "Sunday",
        Body::Service {
            core: ServiceCore::default(),
            content,
        },
    );
    let file = source.dir.path().join("Sunday.opal-service");
    library
        .write_service_file(&service, &file, false, ThemeLevel::Item)
        .unwrap();

    let destination = Fixture::new("passage-destination");
    let mut other = destination.create();
    let web = other
        .add_bible(opal_bible::Bible {
            info: opal_bible::BibleInfo {
                name: "World English Bible".into(),
                abbreviation: "WEB".into(),
                ..opal_bible::BibleInfo::default()
            },
            books: Vec::new(),
        })
        .unwrap();
    let opened = other
        .open_service_file(&file, PackLimits::default())
        .unwrap();
    let passage = opened.service.body.service().unwrap().entries[0]
        .passage
        .clone()
        .unwrap();
    assert_eq!(passage.bible, web.id);
    assert_eq!(passage.carried[0].bible, web.id, "the words follow too");
    assert_eq!(other.bibles().len(), 1, "no Bible is added");
}

fn theme(bytes: &[u8]) -> Item {
    Item::from_slice(bytes).unwrap().item
}

fn service_of(entries: Vec<ServiceEntry>) -> Item {
    let content = ServiceContent {
        entries,
        ..ServiceContent::default()
    };
    Item::new(
        ItemId::generate(),
        "Sunday",
        Body::Service {
            core: ServiceCore::default(),
            content,
        },
    )
}

fn passage_entry(id: &str) -> ServiceEntry {
    let passage = PassageRef {
        bible: "web".into(),
        reference: "John 3:16".into(),
        ..PassageRef::default()
    };
    ServiceEntry::of_passage(id, passage, "John 3:16")
}

/// The ids of the themes in the service file at `path`.
fn themes_in(path: &std::path::Path) -> Vec<ItemId> {
    let reader = PackReader::open(path, PackLimits::default()).unwrap();
    let themes = reader.items.iter().filter(|i| i.kind() == Kind::Theme);
    themes.map(|item| item.id).collect()
}

fn themes_of(service: &Item) -> LibraryThemes {
    service.body.service().unwrap().themes.clone()
}

/// A service that shows with its library's default and Bible themes takes
/// them along, and shows with them in a library with others.
#[test]
fn a_service_file_brings_the_default_themes_it_shows_with() {
    let (light, dark) = (theme(LIGHT), theme(DARK));
    let source = Fixture::new("defaults-source");
    let mut library = source.create();
    let hymn = song("Be Thou My Vision", "Be thou my vision");
    for item in [&hymn, &light, &dark] {
        library.save_item(item.clone()).unwrap();
    }
    let defaults = LibraryThemes {
        default: Some(light.id),
        bible: Some(dark.id),
        ..LibraryThemes::default()
    };
    library.set_themes(defaults.clone()).unwrap();
    let service = service_of(vec![
        ServiceEntry::of_item("e1", &hymn),
        passage_entry("e2"),
    ]);
    let file = source.dir.path().join("Sunday.opal-service");
    library
        .write_service_file(&service, &file, false, ThemeLevel::Item)
        .unwrap();
    assert_eq!(themes_in(&file), [light.id, dark.id]);

    // The library it came from follows its own defaults, changed since.
    library.set_themes(LibraryThemes::default()).unwrap();
    let opened = library
        .open_service_file(&file, PackLimits::default())
        .unwrap();
    assert!(themes_of(&opened.service).is_empty());

    // A library with other defaults shows the service as it was.
    let destination = Fixture::new("defaults-destination");
    let mut other = destination.create();
    let mut plain = theme(DARK);
    plain.id = ItemId::generate();
    other.save_item(plain.clone()).unwrap();
    let ours = LibraryThemes {
        default: Some(plain.id),
        bible: Some(plain.id),
        ..LibraryThemes::default()
    };
    other.set_themes(ours.clone()).unwrap();
    let opened = other
        .open_service_file(&file, PackLimits::default())
        .unwrap();
    assert_eq!(themes_of(&opened.service), defaults);
    assert_eq!(other.manifest().themes, ours, "its own defaults stay");
    assert!(other.read_item(&light.id).is_ok());

    // One with the same defaults needs nothing chosen.
    other.set_themes(defaults).unwrap();
    let opened = other
        .open_service_file(&file, PackLimits::default())
        .unwrap();
    assert!(themes_of(&opened.service).is_empty());
}

/// Default themes nothing shows with stay behind.
#[test]
fn a_service_file_leaves_out_default_themes_it_does_not_show_with() {
    let (light, dark) = (theme(LIGHT), theme(DARK));
    let source = Fixture::new("defaults-unused");
    let mut library = source.create();
    let mut hymn = song("Be Thou My Vision", "Be thou my vision");
    hymn.theme = Some(ThemeRef {
        theme: Some(dark.id),
        ..ThemeRef::default()
    });
    for item in [&hymn, &light, &dark] {
        library.save_item(item.clone()).unwrap();
    }
    library
        .set_themes(LibraryThemes {
            default: Some(light.id),
            bible: Some(light.id),
            ..LibraryThemes::default()
        })
        .unwrap();
    let file = source.dir.path().join("Sunday.opal-service");
    let save = |service: &Item, level| {
        library
            .write_service_file(service, &file, false, level)
            .unwrap();
        themes_in(&file)
    };
    let service = service_of(vec![
        ServiceEntry::heading("e1", "Welcome"),
        ServiceEntry::of_item("e2", &hymn),
    ]);
    assert_eq!(save(&service, ThemeLevel::Item), [dark.id]);
    // At service level the song's own theme gives way to the default.
    let found = save(&service, ThemeLevel::Service);
    assert!(found.contains(&light.id), "{found:?}");
    // A theme for the service leaves the default nothing to do.
    let mut themed = service;
    if let Body::Service { content, .. } = &mut themed.body {
        content.themes.default = Some(dark.id);
    }
    for level in ThemeLevel::ALL {
        assert_eq!(save(&themed, level), [dark.id]);
    }
}

/// Passages that show with the service's theme do in a library with a
/// Bible theme too.
#[test]
fn passages_keep_the_services_theme_in_a_library_with_a_bible_theme() {
    let (light, dark) = (theme(LIGHT), theme(DARK));
    let source = Fixture::new("passage-theme-source");
    let mut library = source.create();
    library.save_item(light.clone()).unwrap();
    let mut service = service_of(vec![passage_entry("e1")]);
    if let Body::Service { content, .. } = &mut service.body {
        content.themes.default = Some(light.id);
    }
    let file = source.dir.path().join("Sunday.opal-service");
    library
        .write_service_file(&service, &file, false, ThemeLevel::Item)
        .unwrap();

    let destination = Fixture::new("passage-theme-destination");
    let mut other = destination.create();
    other.save_item(dark.clone()).unwrap();
    other
        .set_themes(LibraryThemes {
            bible: Some(dark.id),
            ..LibraryThemes::default()
        })
        .unwrap();
    let opened = other
        .open_service_file(&file, PackLimits::default())
        .unwrap();
    assert_eq!(themes_of(&opened.service).bible, Some(light.id));
}

/// Without media, a theme's video stays behind; its picture goes.
#[test]
fn a_service_file_without_media_leaves_out_theme_videos() {
    let source = Fixture::new("theme-video");
    let mut library = source.create();
    let hymn = song("Be Thou My Vision", "Be thou my vision");
    library.save_item(hymn.clone()).unwrap();
    let mut save = |kind, name: &str| {
        let bytes = name.as_bytes().repeat(100);
        let stored = library.add_asset_bytes(&bytes, name).unwrap();
        let mut look = theme(LIGHT);
        look.id = ItemId::generate();
        let mut background = Background::new(kind);
        background.asset = Some(stored.asset);
        set_background(&mut look, background).unwrap();
        library.save_item(look.clone()).unwrap();
        library
            .set_themes(LibraryThemes {
                default: Some(look.id),
                ..LibraryThemes::default()
            })
            .unwrap();
        let service = service_of(vec![ServiceEntry::of_item("e1", &hymn)]);
        [false, true].map(|without_media| {
            let file = source.dir.path().join(format!("{name}.opal-service"));
            library
                .write_service_file(&service, &file, without_media, ThemeLevel::Item)
                .unwrap()
                .assets
        })
    };
    let [with, without] = save(BackgroundKind::Video, "waves.mp4");
    assert_eq!(with, without + 1, "only the video stays behind");
    let [with, without] = save(BackgroundKind::Picture, "hills.png");
    assert_eq!(with, without, "a picture always goes");
    assert!(with > 0);
}

/// How big a pack's files are is no matter while the disk has room for
/// what the library lacks; without it, nothing is imported.
#[test]
fn packs_and_service_files_need_room_on_the_disk() {
    let source = Fixture::new("space-source");
    let mut library = source.create();
    let video = vec![7_u8; 100_000];
    let stored = library.add_asset_bytes(&video, "waves.mp4").unwrap();
    let mut hymn = song("Be Thou My Vision", "Be thou my vision");
    hymn.add_asset(&stored.asset);
    library.save_item(hymn.clone()).unwrap();
    let pack = source.dir.path().join("songs.opal-pack");
    library.export_pack(&[hymn.id], &pack).unwrap();
    let service = service_of(vec![ServiceEntry::of_item("e1", &hymn)]);
    let file = source.dir.path().join("Sunday.opal-service");
    library
        .write_service_file(&service, &file, false, ThemeLevel::Item)
        .unwrap();

    let limits = |space| PackLimits {
        // Far less than the video: only the text counts against it.
        total: 20_000,
        space: Some(space),
        ..PackLimits::default()
    };
    let destination = Fixture::new("space-destination");
    let mut other = destination.create();
    let full = |error: LibraryError| {
        assert!(
            matches!(&error, LibraryError::Io { source, .. }
                if source.kind() == std::io::ErrorKind::StorageFull),
            "{error:?}"
        );
    };
    let choices = ImportChoices::default();
    full(
        other
            .import_pack(&pack, &choices, limits(100_000))
            .unwrap_err(),
    );
    full(other.open_service_file(&file, limits(100_000)).unwrap_err());
    assert!(other.is_empty());
    assert!(!other.has_asset(stored.asset.hash().unwrap()));

    other.import_pack(&pack, &choices, limits(120_000)).unwrap();
    assert!(other.has_asset(stored.asset.hash().unwrap()));
    // The library has all of it now, so opening the service adds nothing.
    other.open_service_file(&file, limits(0)).unwrap();
    // The disk itself is asked when no room is given.
    let fresh = Fixture::new("space-fresh");
    let opened = fresh
        .create()
        .open_service_file(&file, PackLimits::default())
        .unwrap();
    assert_eq!(opened.report.added, 1);
}
