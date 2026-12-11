//! Folders in the Media and Presentations tabs, tags, and saved filters.

use crate::support;

use std::path::PathBuf;

use opal_library::{Change, FolderRoot, Library, LibraryError, SearchQuery, Sort};
use opal_model::media::{MediaContent, MediaType};
use opal_model::{Body, Item, ItemId, LibraryManifest, SavedFilter};
use support::{Fixture, song};

/// A picture item using a real asset, saved in the library.
fn picture(library: &mut Library, fixture: &Fixture, title: &str, tags: &[&str]) -> Item {
    let source = fixture.dir.path().join(format!("{title}.png"));
    std::fs::write(&source, title.as_bytes()).unwrap();
    let stored = library.add_asset(&source).unwrap();
    let mut item = Item::new(
        ItemId::generate(),
        title,
        Body::Media {
            core: opal_model::Extra::new(),
            content: MediaContent {
                media_type: MediaType::Image,
                asset: stored.asset.clone(),
                file_name: Some(format!("{title}.png")),
                width: None,
                height: None,
                duration: None,
                start: None,
                end: None,
                looped: None,
                volume: None,
                fit: None,
                focus: None,
                background: None,
                extra: opal_model::Extra::new(),
            },
        },
    );
    item.add_asset(&stored.asset);
    item.tags = tags.iter().map(|t| (*t).to_owned()).collect();
    library.save_item(item.clone()).unwrap();
    item
}

fn path_of(library: &Library, item: &Item) -> String {
    library.entry(&item.id).unwrap().path
}

fn in_folder(library: &Library, folder: &str, subfolders: bool) -> Vec<String> {
    let results = library
        .search(&SearchQuery {
            folder: Some(folder.to_owned()),
            subfolders,
            kinds: vec![opal_model::Kind::Media],
            sort: Sort::Title,
            limit: 50,
            ..SearchQuery::default()
        })
        .unwrap();
    results
        .hits
        .into_iter()
        .map(|hit| hit.entry.summary.title)
        .collect()
}

#[test]
fn moving_into_folders_keeps_ids_and_assets_and_can_be_undone() {
    let fixture = Fixture::new("folders-move");
    let mut library = fixture.create();
    let snow = picture(&mut library, &fixture, "Snow", &[]);
    // New media go in the folder for the month they were added, with
    // their file beside them.
    assert_eq!(path_of(&library, &snow), "media/2026/11/snow.opal");
    assert!(fixture.file("media/2026/11/Snow.png").exists());
    let asset = snow.asset_refs()[0].clone();

    let made = library
        .create_folder(FolderRoot::Media, " Backgrounds / Christmas ")
        .unwrap();
    assert_eq!(made, "Backgrounds/Christmas");
    assert!(matches!(
        library.create_folder(FolderRoot::Media, "backgrounds"),
        Err(LibraryError::FolderExists(_))
    ));
    assert!(matches!(
        library.move_to_folder(&[snow.id], "Nowhere"),
        Err(LibraryError::FolderNotFound(_))
    ));

    let outcome = library
        .move_to_folder(&[snow.id], "Backgrounds/Christmas")
        .unwrap();
    assert!(matches!(
        &outcome.changes[..],
        [Change::Changed { entry, external: false }] if entry.summary.id == snow.id
    ));
    assert_eq!(
        path_of(&library, &snow),
        "media/Backgrounds/Christmas/snow.opal"
    );
    // The same item, with its picture, which moved with it.
    let read = library.read_item(&snow.id).unwrap().item;
    assert_eq!(read.asset_refs(), snow.asset_refs());
    assert_eq!(
        read.asset_path(&asset),
        Some("media/Backgrounds/Christmas/Snow.png")
    );
    assert!(
        fixture
            .file("media/Backgrounds/Christmas/Snow.png")
            .exists()
    );
    assert!(!fixture.file("media/2026/11/Snow.png").exists());
    assert_eq!(
        in_folder(&library, "Backgrounds/Christmas", false),
        ["Snow"]
    );
    assert_eq!(in_folder(&library, "", false), Vec::<String>::new());
    assert_eq!(in_folder(&library, "Backgrounds", true), ["Snow"]);
    let folders = library.folders(FolderRoot::Media);
    let backgrounds = folders.iter().find(|f| f.path == "Backgrounds").unwrap();
    assert_eq!(backgrounds.items, 1);

    // Undo puts it back, without a copy in the trash.
    library.undo(&outcome.edits).unwrap();
    assert_eq!(path_of(&library, &snow), "media/2026/11/snow.opal");
    assert!(fixture.file("media/2026/11/Snow.png").exists());
    assert!(!fixture.listing().iter().any(|p| p.starts_with(".trash/")));
    library.redo(&outcome.edits).unwrap();
    assert_eq!(
        path_of(&library, &snow),
        "media/Backgrounds/Christmas/snow.opal"
    );

    // Back to the top.
    library.move_to_folder(&[snow.id], "").unwrap();
    assert_eq!(path_of(&library, &snow), "media/snow.opal");
    assert!(fixture.file("media/Snow.png").exists());
}

#[test]
fn an_items_files_folder_moves_with_it_and_is_not_a_folder_of_the_tab() {
    let fixture = Fixture::new("folders-files");
    let mut library = fixture.create();
    let snow = picture(&mut library, &fixture, "Snow", &[]);
    let source = fixture.dir.path().join("Frame.png");
    std::fs::write(&source, b"a frame").unwrap();
    let frame = library.add_asset(&source).unwrap();
    let mut item = library.read_item(&snow.id).unwrap().item;
    item.add_asset(&frame.asset);
    library.save_item(item).unwrap();
    let kept = "media/2026/11/snow.opal.files/Frame.png";
    assert!(fixture.file(kept).exists());
    assert!(
        !library
            .folders(FolderRoot::Media)
            .iter()
            .any(|f| f.path.contains(opal_library::FILES_SUFFIX))
    );

    library.create_folder(FolderRoot::Media, "Winter").unwrap();
    let outcome = library.move_to_folder(&[snow.id], "Winter").unwrap();
    let moved = "media/Winter/snow.opal.files/Frame.png";
    assert!(fixture.file(moved).exists());
    let read = library.read_item(&snow.id).unwrap().item;
    assert_eq!(read.asset_path(&frame.asset), Some(moved));
    library.undo(&outcome.edits).unwrap();
    assert!(fixture.file(kept).exists());
    assert!(!fixture.file(moved).exists());
}

#[test]
fn a_clash_gets_a_new_name_and_songs_cannot_go_in_folders() {
    let fixture = Fixture::new("folders-clash");
    let mut library = fixture.create();
    let first = picture(&mut library, &fixture, "Logo", &[]);
    library.create_folder(FolderRoot::Media, "Brand").unwrap();
    fixture.write("media/Brand/logo.opal", b"not an item");
    library.move_to_folder(&[first.id], "Brand").unwrap();
    assert_eq!(path_of(&library, &first), "media/Brand/logo-2.opal");

    let hymn = song("Hymn", "words");
    library.save_item(hymn.clone()).unwrap();
    assert!(matches!(
        library.move_to_folder(&[hymn.id], "Brand"),
        Err(LibraryError::BadRequest(_))
    ));
}

#[test]
fn renaming_and_deleting_folders_keep_their_items() {
    let fixture = Fixture::new("folders-rename");
    let mut library = fixture.create();
    let snow = picture(&mut library, &fixture, "Snow", &[]);
    let sun = picture(&mut library, &fixture, "Sun", &[]);
    library
        .create_folder(FolderRoot::Media, "Seasons/Winter")
        .unwrap();
    library
        .move_to_folder(&[snow.id], "Seasons/Winter")
        .unwrap();
    library.move_to_folder(&[sun.id], "Seasons").unwrap();

    let (renamed, _) = library
        .rename_folder(FolderRoot::Media, "Seasons", "Weather")
        .unwrap();
    assert_eq!(renamed, "Weather");
    assert_eq!(path_of(&library, &snow), "media/Weather/Winter/snow.opal");
    assert_eq!(path_of(&library, &sun), "media/Weather/sun.opal");
    assert_eq!(in_folder(&library, "Weather/Winter", false), ["Snow"]);
    assert!(matches!(
        library.rename_folder(FolderRoot::Media, "Weather", "a/b"),
        Err(LibraryError::InvalidFolderName(_))
    ));

    // Deleting a folder moves what was in it up a level.
    let outcome = library.delete_folder(FolderRoot::Media, "Weather").unwrap();
    assert_eq!(path_of(&library, &snow), "media/Winter/snow.opal");
    assert_eq!(path_of(&library, &sun), "media/sun.opal");
    assert!(!fixture.file("media/Weather").exists());
    assert_eq!(library.len(), 2);
    // And undoing it puts them back.
    library.undo(&outcome.edits).unwrap();
    assert_eq!(path_of(&library, &snow), "media/Weather/Winter/snow.opal");
    assert_eq!(path_of(&library, &sun), "media/Weather/sun.opal");
}

#[test]
fn moves_outside_opal_keep_the_item_and_its_folder_is_searched() {
    let fixture = Fixture::new("folders-watch");
    let mut library = fixture.create();
    let snow = picture(&mut library, &fixture, "Snow", &["Winter"]);
    // Someone moves the file in a file manager.
    std::fs::create_dir_all(fixture.file("media/Moved")).unwrap();
    std::fs::rename(
        fixture.file("media/2026/11/snow.opal"),
        fixture.file("media/Moved/snow.opal"),
    )
    .unwrap();
    let paths: Vec<PathBuf> = [
        "media/2026/11/snow.opal",
        "media/Moved/snow.opal",
        "media/Moved",
    ]
    .iter()
    .map(|p| fixture.file(p))
    .collect();
    let changes = library.refresh(&paths);
    assert!(matches!(
        &changes[..],
        [Change::Changed { entry, external: true }] if entry.summary.id == snow.id
    ));
    assert_eq!(in_folder(&library, "Moved", false), ["Snow"]);
    let hit = &library
        .search(&SearchQuery {
            text: "snow".into(),
            limit: 5,
            ..SearchQuery::default()
        })
        .unwrap()
        .hits[0];
    assert_eq!(hit.columns.get("folder").map(String::as_str), Some("Moved"));
    assert_eq!(hit.columns.get("tags").map(String::as_str), Some("Winter"));
}

#[test]
fn tags_filter_and_are_listed() {
    let fixture = Fixture::new("folders-tags");
    let mut library = fixture.create();
    picture(&mut library, &fixture, "Snow", &["Christmas", "Winter"]);
    picture(&mut library, &fixture, "Star", &["christmas"]);
    picture(&mut library, &fixture, "Sun", &["Summer"]);
    let tagged = |tags: &[&str]| -> Vec<String> {
        library
            .search(&SearchQuery {
                tags: tags.iter().map(|t| (*t).to_owned()).collect(),
                sort: Sort::Title,
                limit: 50,
                ..SearchQuery::default()
            })
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| hit.entry.summary.title)
            .collect()
    };
    assert_eq!(tagged(&["CHRISTMAS"]), ["Snow", "Star"]);
    assert_eq!(tagged(&["Christmas", "Winter"]), ["Snow"]);
    assert_eq!(tagged(&["Easter"]), Vec::<String>::new());
    // Typing a tag finds it too.
    let found = library
        .search(&SearchQuery {
            text: "summ".into(),
            limit: 5,
            ..SearchQuery::default()
        })
        .unwrap();
    assert_eq!(found.hits[0].entry.summary.title, "Sun");
    assert_eq!(
        library.tags(&[opal_model::Kind::Media]).unwrap(),
        [
            ("Christmas".to_owned(), 2),
            ("Summer".to_owned(), 1),
            ("Winter".to_owned(), 1)
        ]
    );
    assert_eq!(library.tags(&[opal_model::Kind::Song]).unwrap(), []);
}

#[test]
fn saved_filters_round_trip_in_the_manifest() {
    let fixture = Fixture::new("folders-filters");
    let mut library = fixture.create();
    let filter = SavedFilter {
        name: "Christmas loops".into(),
        tab: "media".into(),
        query: "snow".into(),
        folder: Some("Backgrounds".into()),
        tags: vec!["Christmas".into()],
        types: vec!["video".into()],
        favourites: true,
        extra: opal_model::Extra::new(),
    };
    library.set_saved_filters(vec![filter.clone()]).unwrap();
    drop(library);
    let text = fixture.read("library.opal-library");
    assert!(text.contains("\"savedFilters\""), "{text}");
    let (library, _) = fixture.open();
    assert_eq!(library.manifest().saved_filters, [filter]);
    // Fields a newer Opal adds are kept.
    let mut manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    manifest["savedFilters"][0]["colour"] = "#ff0000".into();
    let loaded = LibraryManifest::from_slice(manifest.to_string().as_bytes())
        .unwrap()
        .manifest;
    assert!(loaded.saved_filters[0].extra.contains_key("colour"));
    assert!(
        loaded
            .to_canonical_string()
            .contains("\"colour\": \"#ff0000\"")
    );
}
