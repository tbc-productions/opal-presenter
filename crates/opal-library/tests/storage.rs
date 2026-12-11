//! Opening, saving, deleting and undoing in a library folder.

use crate::support;

use std::time::Duration;

use opal_library::{CACHE_FILE, Change, Library, LibraryError};
use opal_model::{Item, ItemId, Kind};
use support::{Fixture, song, song_file};

const EMPHASIS: &[u8] = include_bytes!("../../../schemas/examples/emphasis.opal");
const BE_THOU: &[u8] = include_bytes!("../../../schemas/examples/be-thou-my-vision.opal");

#[test]
fn creates_a_library_and_refuses_to_create_one_twice() {
    let fixture = Fixture::new("create");
    let library = fixture.create();
    assert_eq!(library.manifest().name, "Test Library");
    assert!(library.is_empty());
    assert_eq!(fixture.listing(), ["library.opal-library"]);
    assert!(matches!(
        Library::create(&fixture.root(), "Again", &fixture.options()),
        Err(LibraryError::AlreadyALibrary { .. })
    ));
    assert!(matches!(
        Library::open(fixture.dir.path(), &fixture.options()),
        Err(LibraryError::NotALibrary { .. })
    ));
}

#[test]
fn saves_new_items_under_readable_names_in_their_folder() {
    let fixture = Fixture::new("save-new");
    let mut library = fixture.create();
    let item = song("Sublime Gracia del Señor", "Sublime [G]gracia");
    let id = item.id;
    let outcome = library.save_item(item).unwrap();

    assert!(
        matches!(&outcome.changes[..], [Change::Added { entry, external: false }] if entry.summary.id == id)
    );
    assert_eq!(
        fixture.listing(),
        [
            "library.opal-library",
            "songs/sublime-gracia-del-senor.opal"
        ]
    );
    let saved = Item::from_slice(
        fixture
            .read("songs/sublime-gracia-del-senor.opal")
            .as_bytes(),
    )
    .unwrap()
    .item;
    assert_eq!(
        saved.created.as_ref().unwrap().as_str(),
        "2026-11-29T10:00:00Z"
    );
    assert_eq!(saved.modified, saved.created);
    // What was written is canonical.
    assert_eq!(
        saved.to_canonical_string(),
        fixture.read("songs/sublime-gracia-del-senor.opal")
    );

    // A second song with the same title gets its own file.
    library
        .save_item(song("Sublime Gracia del Señor", "Otra"))
        .unwrap();
    assert!(
        fixture
            .file("songs/sublime-gracia-del-senor-2.opal")
            .exists()
    );
    assert_eq!(library.len(), 2);
}

#[test]
fn saving_again_writes_over_the_same_file_and_unchanged_saves_do_nothing() {
    let fixture = Fixture::new("save-again");
    let mut library = fixture.create();
    let mut item = song("Amazing Grace", "Amazing grace");
    library.save_item(item.clone()).unwrap();
    let first = fixture.read("songs/amazing-grace.opal");

    // The same content again: nothing happens, even `modified` stays.
    fixture.clock.advance(Duration::from_secs(60));
    let outcome = library.save_item(item.clone()).unwrap();
    assert!(outcome.changes.is_empty() && outcome.edits.is_empty());
    assert_eq!(fixture.read("songs/amazing-grace.opal"), first);

    // A new title keeps the file name: identity is the id.
    item.title = "Amazing Grace (My Chains Are Gone)".into();
    let outcome = library.save_item(item.clone()).unwrap();
    assert!(
        matches!(&outcome.changes[..], [Change::Changed { entry, .. }] if entry.path == "songs/amazing-grace.opal")
    );
    let saved = Item::from_slice(fixture.read("songs/amazing-grace.opal").as_bytes())
        .unwrap()
        .item;
    assert_eq!(saved.title, "Amazing Grace (My Chains Are Gone)");
    assert_eq!(saved.modified.unwrap().as_str(), "2026-11-29T10:01:00Z");
    assert_eq!(fixture.listing().len(), 2);
}

#[test]
fn refuses_items_with_errors_and_items_from_newer_versions() {
    let fixture = Fixture::new("refuse");
    let mut library = fixture.create();
    let mut bad = song("", "words");
    bad.title.clear();
    assert!(
        matches!(library.save_item(bad), Err(LibraryError::Invalid { issues }) if !issues.is_empty())
    );

    let id = ItemId::generate();
    let newer = String::from_utf8(song_file(id, "From the future", "words"))
        .unwrap()
        .replace("\"version\": 1", "\"version\": 7");
    fixture.write("songs/from-the-future.opal", newer);
    let (mut library, _) = fixture.open();
    let entry = library.entry(&id).unwrap();
    assert!(entry.summary.read_only);
    let read = library.read_item(&id).unwrap();
    assert!(read.read_only);
    assert!(matches!(
        library.save_item(read.item),
        Err(LibraryError::ReadOnly(_))
    ));
    assert!(fixture.listing().len() == 2, "nothing was written");
}

#[test]
fn saving_refreshes_style_snapshots_from_the_library() {
    let fixture = Fixture::new("styles");
    fixture.create();
    fixture.write("styles/emphasis.opal", EMPHASIS);
    let (mut library, _) = fixture.open();
    let mut item = Item::from_slice(BE_THOU).unwrap().item;
    // Pretend the snapshot is out of date.
    item.style_fallbacks
        .values_mut()
        .for_each(|fallback| fallback.name = "Old name".into());
    library.save_item(item.clone()).unwrap();
    let saved = library.read_item(&item.id).unwrap().item;
    let emphasis: ItemId = "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11".parse().unwrap();
    assert_eq!(saved.style_fallbacks[&emphasis].name, "Emphasis");
    // A style the library does not have keeps its old snapshot.
    let other: ItemId = "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a12".parse().unwrap();
    assert_eq!(saved.style_fallbacks[&other].name, "Old name");
}

#[test]
fn start_up_reads_only_files_that_changed() {
    let fixture = Fixture::new("start-up");
    let mut library = fixture.create();
    for n in 0..5 {
        library
            .save_item(song(&format!("Song {n}"), "words"))
            .unwrap();
    }
    drop(library);
    fixture.settle();

    let (library, report) = fixture.open();
    assert_eq!(library.len(), 5);
    assert_eq!((report.files, report.read, report.unchanged), (5, 0, 5));

    // One file edited elsewhere, one added, one removed.
    let edited = library.entries()[0].clone();
    let id = edited.summary.id;
    drop(library);
    fixture.write(&edited.path, song_file(id, "Edited elsewhere", "words"));
    fixture.write(
        "songs/new.opal",
        song_file(ItemId::generate(), "New", "words"),
    );
    std::fs::remove_file(fixture.file("songs/song-4.opal")).unwrap();

    let (library, report) = fixture.open();
    assert_eq!((report.files, report.read, report.unchanged), (5, 2, 3));
    assert_eq!(
        library.entry(&id).unwrap().summary.title,
        "Edited elsewhere"
    );
    assert_eq!(library.len(), 5);
}

#[test]
fn the_cache_lives_in_the_cache_folder_never_in_the_library() {
    let fixture = Fixture::new("cache-place");
    let mut library = fixture.create();
    library.save_item(song("One", "words")).unwrap();
    let id = library.id();
    assert!(
        fixture
            .cache
            .path()
            .join(id.to_string())
            .join(CACHE_FILE)
            .exists()
    );
    assert!(
        fixture
            .listing()
            .iter()
            .all(|path| !path.contains("sqlite"))
    );

    // A damaged cache is started again, not fatal.
    drop(library);
    std::fs::write(
        fixture.cache.path().join(id.to_string()).join(CACHE_FILE),
        "rubbish",
    )
    .unwrap();
    let (library, report) = fixture.open();
    assert_eq!(library.len(), 1);
    assert_eq!(report.read, 1);
}

#[test]
fn files_that_cannot_be_read_are_reported_not_fatal() {
    let fixture = Fixture::new("unreadable");
    fixture.create();
    fixture.write("songs/broken.opal", "{ this is not json");
    fixture.write(
        "songs/fine.opal",
        song_file(ItemId::generate(), "Fine", "words"),
    );
    fixture.write("notes.txt", "not an item");
    let (library, report) = fixture.open();
    assert_eq!(library.len(), 1);
    assert_eq!(report.unreadable.len(), 1);
    assert_eq!(report.unreadable[0].0, "songs/broken.opal");
    assert_eq!(report.unreadable[0].1.fluent_id, "library-load-not-json");
    assert_eq!(library.unreadable().len(), 1);
}

#[test]
fn items_are_found_anywhere_but_hidden_folders_are_skipped() {
    let fixture = Fixture::new("finding");
    fixture.create();
    fixture.write(
        "Somewhere/Deep/Down/song.OPAL",
        song_file(ItemId::generate(), "Deep", "w"),
    );
    fixture.write(
        ".trash/2026-11-01/songs/old.opal",
        song_file(ItemId::generate(), "Old", "w"),
    );
    fixture.write(".git/x.opal", song_file(ItemId::generate(), "Git", "w"));
    fixture.write("songs/.amazing-grace.opal.icloud", "placeholder");
    let (library, report) = fixture.open();
    assert_eq!(library.len(), 1);
    assert_eq!(library.entries()[0].summary.title, "Deep");
    assert_eq!(report.placeholders, 1);
}

#[test]
fn delete_moves_to_the_trash_and_undo_brings_it_back() {
    let fixture = Fixture::new("delete");
    let mut library = fixture.create();
    let item = song("Amazing Grace", "Amazing grace");
    let id = item.id;
    let saved = library.save_item(item).unwrap();
    let original = fixture.read("songs/amazing-grace.opal");

    let deleted = library.delete_item(&id).unwrap();
    assert_eq!(
        deleted.changes,
        [Change::Removed {
            id,
            external: false
        }]
    );
    assert!(library.entry(&id).is_none());
    assert_eq!(
        fixture.listing(),
        [
            ".trash/2026-11-29/songs/amazing-grace.opal",
            "library.opal-library"
        ]
    );

    library.undo(&deleted.edits).unwrap();
    assert_eq!(fixture.read("songs/amazing-grace.opal"), original);
    assert!(library.entry(&id).is_some());

    library.redo(&deleted.edits).unwrap();
    assert!(library.entry(&id).is_none());
    // The trash keeps both copies.
    assert!(
        fixture
            .file(".trash/2026-11-29/songs/amazing-grace-2.opal")
            .exists()
    );

    library.undo(&deleted.edits).unwrap();
    library.undo(&saved.edits).unwrap();
    assert!(library.is_empty());
    assert!(!fixture.file("songs/amazing-grace.opal").exists());
}

#[test]
fn undo_refuses_when_the_file_changed_outside_opal() {
    let fixture = Fixture::new("undo-outside");
    let mut library = fixture.create();
    let mut item = song("Amazing Grace", "Amazing grace");
    library.save_item(item.clone()).unwrap();
    item.title = "Changed".into();
    let edit = library.save_item(item.clone()).unwrap();

    // Someone else edits the file.
    fixture.write(
        "songs/amazing-grace.opal",
        song_file(item.id, "Theirs", "words"),
    );
    assert!(matches!(
        library.undo(&edit.edits),
        Err(LibraryError::ChangedOutside { path }) if path == "songs/amazing-grace.opal"
    ));
    assert!(fixture.read("songs/amazing-grace.opal").contains("Theirs"));
}

#[test]
fn duplicates_get_a_new_id_and_file() {
    let fixture = Fixture::new("duplicate");
    let mut library = fixture.create();
    let item = song("Amazing Grace", "Amazing grace");
    let id = item.id;
    library.save_item(item).unwrap();
    let (copy, outcome) = library
        .duplicate_item(&id, Some("Amazing Grace (Youth)".into()))
        .unwrap();
    assert_ne!(copy, id);
    assert!(
        matches!(&outcome.changes[..], [Change::Added { entry, .. }] if entry.path == "songs/amazing-grace-youth.opal")
    );
    assert_eq!(library.entry(&copy).unwrap().summary.kind, Kind::Song);
    assert_eq!(library.len(), 2);
}

#[test]
fn old_trash_is_emptied_after_thirty_days() {
    let fixture = Fixture::new("purge");
    let mut library = fixture.create();
    let item = song("Gone", "words");
    let id = item.id;
    library.save_item(item).unwrap();
    library.delete_item(&id).unwrap();
    drop(library);
    fixture.write(".trash/notes.txt", "kept: not a day folder");

    fixture.clock.advance(Duration::from_hours(30 * 24));
    let (_, report) = fixture.open();
    assert_eq!(report.trash_purged, 0);
    fixture.clock.advance(Duration::from_hours(24));
    let (_, report) = fixture.open();
    assert_eq!(report.trash_purged, 1);
    assert_eq!(
        fixture.listing(),
        [".trash/notes.txt", "library.opal-library"]
    );
}

#[test]
fn files_keep_their_names_and_are_stored_once() {
    let fixture = Fixture::new("assets");
    let mut library = fixture.create();
    let source = fixture.dir.path().join("Sunrise Loop.JPG");
    std::fs::write(&source, b"pretend this is a picture").unwrap();
    let first = library.add_asset(&source).unwrap();
    let hash = blake3::hash(b"pretend this is a picture")
        .to_hex()
        .to_string();
    assert_eq!(first.asset.as_str(), format!("blake3:{hash}"));
    // It waits, hidden, until an item that uses it is saved.
    assert_eq!(first.path, format!(".incoming/{hash}/Sunrise Loop.JPG"));
    assert!(!first.existing);

    let mut item = song("Morning", "words");
    item.add_asset(&first.asset);
    library.save_item(item.clone()).unwrap();
    let saved = library.read_item(&item.id).unwrap().item;
    let placed = "songs/morning.opal.files/Sunrise Loop.JPG";
    assert_eq!(saved.asset_path(&first.asset), Some(placed));
    assert_eq!(
        opal_library::asset_path(library.root(), &first.asset),
        Some(opal_model::real_path::real_path(&fixture.file(placed)).unwrap())
    );

    // The same contents under another name are the same file.
    let copy = fixture.dir.path().join("copy.jpeg");
    std::fs::write(&copy, b"pretend this is a picture").unwrap();
    let second = library.add_asset(&copy).unwrap();
    assert!(second.existing);
    assert_eq!(second.path, placed);
    assert_eq!(
        fixture.listing(),
        [
            "library.opal-library".to_owned(),
            "songs/morning.opal".to_owned(),
            placed.to_owned(),
        ]
    );
}

#[test]
fn files_moved_by_hand_are_found_by_hash() {
    let fixture = Fixture::new("moved-by-hand");
    let mut library = fixture.create();
    let source = fixture.dir.path().join("Stage wash.jpg");
    std::fs::write(&source, b"a wash of light").unwrap();
    let stored = library.add_asset(&source).unwrap();
    let mut item = song("Lights", "words");
    item.add_asset(&stored.asset);
    library.save_item(item.clone()).unwrap();
    drop(library);

    std::fs::create_dir_all(fixture.file("Pictures")).unwrap();
    std::fs::rename(
        fixture.file("songs/lights.opal.files/Stage wash.jpg"),
        fixture.file("Pictures/Wash.jpg"),
    )
    .unwrap();
    let (mut library, _) = fixture.open();
    library.wait_for_files();
    assert_eq!(
        library.find_asset(
            &stored.asset,
            Some("songs/lights.opal.files/Stage wash.jpg")
        ),
        Some("Pictures/Wash.jpg".to_owned())
    );
    // Saving the item corrects its path.
    let mut read = library.read_item(&item.id).unwrap().item;
    read.title = "Lighting".into();
    library.save_item(read).unwrap();
    let saved = library.read_item(&item.id).unwrap().item;
    assert_eq!(saved.asset_path(&stored.asset), Some("Pictures/Wash.jpg"));
}

#[test]
fn unused_files_go_to_the_trash_and_come_back_when_used() {
    let fixture = Fixture::new("asset-gc");
    let mut library = fixture.create();
    let source = fixture.dir.path().join("picture.png");
    std::fs::write(&source, b"picture").unwrap();
    let stored = library.add_asset(&source).unwrap();
    let unused_source = fixture.dir.path().join("unused.png");
    std::fs::write(&unused_source, b"nobody uses this").unwrap();
    let unused = library.add_asset(&unused_source).unwrap();
    let mut used = song("Uses the picture", "words");
    used.add_asset(&stored.asset);
    used.add_asset(&unused.asset);
    library.save_item(used.clone()).unwrap();
    let kept = "songs/uses-the-picture.opal.files/picture.png";
    let dropped = "songs/uses-the-picture.opal.files/unused.png";
    assert!(fixture.file(dropped).exists());
    // The song stops using one of them.
    let mut read = library.read_item(&used.id).unwrap().item;
    read.set_assets(std::slice::from_ref(&stored.asset));
    library.save_item(read).unwrap();
    drop(library);

    // Files are left alone for a day.
    let (mut library, report) = fixture.open();
    library.wait_for_files();
    assert_eq!(report.assets_collected, 0);
    assert_eq!(library.collect_unused_assets(), 0);
    // Make both look old to the library's clock (a fixed date in tests, so
    // the real clock would make them look new once that date has passed).
    let old = fixture.clock.now() - Duration::from_hours(3 * 24);
    for path in [kept, dropped] {
        let file = std::fs::File::options()
            .append(true)
            .open(fixture.file(path))
            .unwrap();
        file.set_modified(old).unwrap();
    }
    drop(library);
    // Opening the library (once its files are hashed) sweeps them.
    let (mut library, report) = fixture.open();
    library.wait_for_files();
    assert!(report.assets_collected <= 1);
    assert!(fixture.file(kept).exists());
    assert!(!fixture.file(dropped).exists());
    assert!(
        fixture
            .file(&format!(".trash/2026-11-29/{dropped}"))
            .exists()
    );

    // Saving an item that uses it again brings it back where it was.
    let mut again = library.read_item(&used.id).unwrap().item;
    again.add_asset_at(&unused.asset, dropped);
    library.save_item(again).unwrap();
    assert!(fixture.file(dropped).exists());
}

#[test]
fn writes_leave_no_temporary_files() {
    let fixture = Fixture::new("atomic");
    let mut library = fixture.create();
    for n in 0..20 {
        let mut item = song("Same", "words");
        item.title = format!("Song {}", n % 3);
        library.save_item(item).unwrap();
    }
    assert!(
        fixture
            .listing()
            .iter()
            .all(|path| !path.contains(".opal-tmp"))
    );
    // A stale temporary file from a crash is cleaned up at start-up...
    fixture.write("songs/.song.opal.123.opal-tmp", "half");
    let path = fixture.file("songs/.song.opal.123.opal-tmp");
    let file = std::fs::File::options().append(true).open(&path).unwrap();
    file.set_modified(std::time::SystemTime::now() - Duration::from_hours(2 * 24))
        .unwrap();
    drop(file);
    // ...but a fresh one (another copy of Opal writing now) is left.
    fixture.write("songs/.other.opal.456.opal-tmp", "being written");
    drop(library);
    fixture.open();
    assert!(!path.exists());
    assert!(fixture.file("songs/.other.opal.456.opal-tmp").exists());
}

#[test]
fn loops_are_kept_flat_in_their_own_folder() {
    let fixture = Fixture::new("loops");
    let mut library = fixture.create();
    let notices = Item::from_slice(include_bytes!(
        "../../../schemas/examples/sunday-notices.opal"
    ))
    .unwrap()
    .item;
    assert_eq!(notices.kind(), Kind::Loop);
    library.save_item(notices).unwrap();
    assert_eq!(
        fixture.listing(),
        ["library.opal-library", "loops/sunday-notices.opal"]
    );
}
