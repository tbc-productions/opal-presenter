//! Sync simulation: what sync clients, file managers and people do to a
//! library folder behind Opal's back, and how the library copes.
//!
//! These tests call `Library::refresh` with the paths a watcher would report,
//! so they are deterministic; `watcher_reports_external_changes` checks the
//! real watcher once.

use crate::support;

use std::path::PathBuf;
use std::time::Duration;

use opal_library::{
    Batch, Change, ConflictKind, CopyName, Library, Resolution, SyncClient, Watcher,
};
use opal_model::{Item, ItemId};
use support::{Fixture, song, song_file};

/// A library with one song saved by Opal at `songs/amazing-grace.opal`.
fn with_song(name: &str) -> (Fixture, Library, Item) {
    let fixture = Fixture::new(name);
    let mut library = fixture.create();
    let item = song("Amazing Grace", "Amazing [G]grace");
    library.save_item(item.clone()).unwrap();
    let item = library.read_item(&item.id).unwrap().item;
    (fixture, library, item)
}

fn edited(item: &Item, title: &str) -> Vec<u8> {
    let mut item = item.clone();
    title.clone_into(&mut item.title);
    item.to_canonical_bytes()
}

fn refresh(fixture: &Fixture, library: &mut Library, paths: &[&str]) -> Vec<Change> {
    let paths: Vec<PathBuf> = paths.iter().map(|p| fixture.file(p)).collect();
    library.refresh(&paths)
}

#[test]
fn opals_own_writes_do_not_echo_back() {
    let (fixture, mut library, item) = with_song("echo");
    let mut retitled = item.clone();
    retitled.title = "Changed by Opal".into();
    library.save_item(retitled).unwrap();
    // The watcher reports the file Opal just wrote (and the temporary file).
    let changes = refresh(
        &fixture,
        &mut library,
        &[
            "songs/amazing-grace.opal",
            "songs/.amazing-grace.opal.1.opal-tmp",
            "songs",
        ],
    );
    assert_eq!(changes, []);
    // And the trash, after a delete.
    library.delete_item(&item.id).unwrap();
    let changes = refresh(
        &fixture,
        &mut library,
        &["songs/amazing-grace.opal", ".trash"],
    );
    assert_eq!(changes, []);
}

#[test]
fn external_edits_adds_and_deletes_are_announced() {
    let (fixture, mut library, item) = with_song("external");
    fixture.write(
        "songs/amazing-grace.opal",
        edited(&item, "Edited on the laptop"),
    );
    let changes = refresh(&fixture, &mut library, &["songs/amazing-grace.opal"]);
    assert!(
        matches!(&changes[..], [Change::Changed { entry, external: true }] if entry.summary.title == "Edited on the laptop")
    );

    let other = ItemId::generate();
    fixture.write("songs/new.opal", song_file(other, "New", "words"));
    let changes = refresh(&fixture, &mut library, &["songs/new.opal"]);
    assert!(
        matches!(&changes[..], [Change::Added { entry, external: true }] if entry.summary.id == other)
    );

    std::fs::remove_file(fixture.file("songs/new.opal")).unwrap();
    let changes = refresh(&fixture, &mut library, &["songs/new.opal"]);
    assert_eq!(
        changes,
        [Change::Removed {
            id: other,
            external: true
        }]
    );
}

#[test]
fn renames_and_moved_folders_keep_the_item() {
    let (fixture, mut library, item) = with_song("rename");
    std::fs::create_dir_all(fixture.file("Hymns")).unwrap();
    std::fs::rename(
        fixture.file("songs/amazing-grace.opal"),
        fixture.file("Hymns/Amazing Grace.opal"),
    )
    .unwrap();
    let changes = refresh(
        &fixture,
        &mut library,
        &["songs/amazing-grace.opal", "Hymns/Amazing Grace.opal"],
    );
    assert!(
        matches!(&changes[..], [Change::Changed { entry, external: true }] if entry.path == "Hymns/Amazing Grace.opal")
    );
    assert_eq!(
        library.entry(&item.id).unwrap().path,
        "Hymns/Amazing Grace.opal"
    );

    // A whole folder renamed: the watcher may only name the folders.
    std::fs::rename(fixture.file("Hymns"), fixture.file("Old Hymns")).unwrap();
    let changes = refresh(&fixture, &mut library, &["Hymns", "Old Hymns"]);
    assert_eq!(changes.len(), 1);
    assert_eq!(
        library.entry(&item.id).unwrap().path,
        "Old Hymns/Amazing Grace.opal"
    );
}

#[test]
fn partial_writes_keep_the_last_good_version_until_complete() {
    let (fixture, mut library, item) = with_song("partial");
    let full = edited(&item, "Finished writing");
    // A sync client writes the first half, and the watcher fires.
    fixture.write("songs/amazing-grace.opal", &full[..full.len() / 2]);
    let changes = refresh(&fixture, &mut library, &["songs/amazing-grace.opal"]);
    assert!(
        matches!(&changes[..], [Change::Unreadable { path, problem }] if path == "songs/amazing-grace.opal" && problem.fluent_id == "library-load-not-json")
    );
    let entry = library.entry(&item.id).expect("the item is still there");
    assert_eq!(entry.summary.title, "Amazing Grace");
    assert!(entry.problem.is_some());

    // Then the rest.
    fixture.write("songs/amazing-grace.opal", &full);
    let changes = refresh(&fixture, &mut library, &["songs/amazing-grace.opal"]);
    assert!(
        matches!(&changes[..], [Change::Changed { entry, external: true }] if entry.summary.title == "Finished writing" && entry.problem.is_none())
    );
}

#[test]
fn rapid_external_edits_settle_on_the_last() {
    let (fixture, mut library, item) = with_song("rapid");
    for n in 0..50 {
        fixture.write(
            "songs/amazing-grace.opal",
            edited(&item, &format!("Edit {n}")),
        );
        if n % 10 == 0 {
            refresh(&fixture, &mut library, &["songs/amazing-grace.opal"]);
        }
    }
    refresh(&fixture, &mut library, &["songs/amazing-grace.opal"]);
    assert_eq!(library.entry(&item.id).unwrap().summary.title, "Edit 49");
    // Nothing more to report.
    assert_eq!(
        refresh(&fixture, &mut library, &["songs/amazing-grace.opal"]),
        []
    );
}

#[test]
fn placeholder_files_are_not_read_again() {
    let (fixture, library, item) = with_song("placeholder");
    drop(library);
    fixture.settle();
    // A cloud-only file: same size and time, but its content is not on
    // this computer (reading it would download it, or fail).
    let path = fixture.file("songs/amazing-grace.opal");
    let metadata = std::fs::metadata(&path).unwrap();
    let modified = metadata.modified().unwrap();
    std::fs::write(&path, vec![0_u8; usize::try_from(metadata.len()).unwrap()]).unwrap();
    std::fs::File::options()
        .append(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    // And an iCloud placeholder for a file never downloaded here.
    fixture.write("songs/.how-great-thou-art.opal.icloud", "bplist");

    let (library, report) = fixture.open();
    assert_eq!(
        (report.read, report.unchanged, report.placeholders),
        (0, 1, 1)
    );
    assert_eq!(
        library.entry(&item.id).unwrap().summary.title,
        "Amazing Grace"
    );
}

#[test]
fn dropbox_conflicted_copies_are_conflicts() {
    let (fixture, mut library, item) = with_song("dropbox");
    let copy = "songs/amazing-grace (Pat's conflicted copy 2026-11-29).opal";
    fixture.write(copy, edited(&item, "Amazing Grace (Pat's words)"));
    let changes = refresh(&fixture, &mut library, &[copy]);
    assert_eq!(
        changes,
        [Change::ConflictFound {
            id: item.id,
            files: vec![copy.to_owned(), "songs/amazing-grace.opal".to_owned()],
        }]
    );
    // Opal keeps showing the original.
    assert_eq!(
        library.entry(&item.id).unwrap().path,
        "songs/amazing-grace.opal"
    );
    assert_eq!(library.len(), 1);

    let conflict = library.conflict(&item.id).unwrap();
    assert_eq!(conflict.kind, ConflictKind::SyncConflict);
    assert_eq!(conflict.files.len(), 2);
    assert!(conflict.files[0].primary);
    assert_eq!(
        conflict.files[1].name,
        Some(CopyName::SyncConflict(SyncClient::Dropbox))
    );
    assert!(!conflict.files[1].identical);
    assert_eq!(
        conflict.files[1].item.as_ref().unwrap().title,
        "Amazing Grace (Pat's words)"
    );
    assert_eq!(
        conflict.suggested,
        Resolution::KeepOne {
            keep: "songs/amazing-grace.opal".into()
        }
    );

    // Keep Pat's version.
    let outcome = library
        .resolve_conflict(&item.id, &Resolution::KeepOne { keep: copy.into() })
        .unwrap();
    assert!(
        outcome
            .changes
            .contains(&Change::ConflictResolved { id: item.id })
    );
    assert_eq!(
        library.entry(&item.id).unwrap().summary.title,
        "Amazing Grace (Pat's words)"
    );
    assert_eq!(library.conflicts(), []);
    // Undo brings the conflict back.
    let changes = library.undo(&outcome.edits).unwrap();
    assert!(matches!(changes.last(), Some(Change::ConflictFound { .. })));
}

#[test]
fn other_sync_clients_conflicted_copies_are_recognised() {
    for (copy, client) in [
        (
            "songs/amazing-grace-DESKTOP-4F3K2.opal",
            SyncClient::OneDrive,
        ),
        ("songs/amazing-grace 2.opal", SyncClient::ICloud),
        (
            "songs/amazing-grace.sync-conflict-20261129-101500-ABCDEFG.opal",
            SyncClient::Syncthing,
        ),
    ] {
        let (fixture, mut library, item) = with_song("clients");
        fixture.write(copy, edited(&item, "Theirs"));
        refresh(&fixture, &mut library, &[copy]);
        let conflict = library.conflict(&item.id).unwrap();
        assert_eq!(conflict.kind, ConflictKind::SyncConflict, "{copy}");
        assert_eq!(conflict.files[1].name, Some(CopyName::SyncConflict(client)));
    }
}

#[test]
fn hand_copied_files_are_offered_as_separate_items() {
    let (fixture, mut library, item) = with_song("copy");
    // Copied in Finder, then retitled in a text editor.
    let copy = "songs/amazing-grace copy.opal";
    fixture.write(copy, edited(&item, "Amazing Grace (Chris Tomlin)"));
    refresh(&fixture, &mut library, &[copy]);
    let conflict = library.conflict(&item.id).unwrap();
    assert_eq!(conflict.kind, ConflictKind::Copy);
    assert_eq!(
        conflict.suggested,
        Resolution::KeepSeparate { file: copy.into() }
    );

    let outcome = library
        .resolve_conflict(&item.id, &conflict.suggested)
        .unwrap();
    assert_eq!(library.len(), 2);
    assert_eq!(library.conflicts(), []);
    let added = outcome
        .changes
        .iter()
        .find_map(|change| match change {
            Change::Added { entry, .. } => Some(entry.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(added.path, copy);
    assert_ne!(added.summary.id, item.id);
    // The file keeps its name; only the id inside changed.
    let copied = Item::from_slice(fixture.read(copy).as_bytes())
        .unwrap()
        .item;
    assert_eq!(copied.id, added.summary.id);
}

#[test]
fn identical_duplicates_in_two_folders_suggest_keeping_one() {
    let (fixture, mut library, item) = with_song("duplicate");
    let bytes = fixture.read("songs/amazing-grace.opal");
    fixture.write("Backup/amazing-grace.opal", &bytes);
    refresh(&fixture, &mut library, &["Backup"]);
    let conflict = library.conflict(&item.id).unwrap();
    assert_eq!(conflict.kind, ConflictKind::DuplicateId);
    assert!(conflict.files.iter().all(|f| f.identical));
    assert!(matches!(conflict.suggested, Resolution::KeepOne { .. }));
}

#[test]
fn a_copy_can_become_a_variation() {
    let fixture = Fixture::new("variation");
    let mut library = fixture.create();
    let mut original = song("Amazing Grace", "Amazing [G]grace, how sweet the sound");
    if let Some(content) = original.body.lyrics_mut() {
        let mut chorus = content.sections[0].clone();
        chorus.id = "c".into();
        chorus.slides = vec![vec![opal_model::Line::Text("My chains are gone".into())]];
        content.sections.push(chorus);
    }
    library.save_item(original.clone()).unwrap();

    // Someone's copy: different words in verse 1, a new bridge, and an order.
    let mut theirs = original.clone();
    theirs.title = "Amazing Grace (modern)".into();
    if let Some(content) = theirs.body.lyrics_mut() {
        content.sections[0].slides = vec![vec![opal_model::Line::Text(
            "Amazing grace, so sweet".into(),
        )]];
        let mut bridge = content.sections[1].clone();
        bridge.id = "b".into();
        bridge.slides = vec![vec![opal_model::Line::Text(
            "The earth shall soon dissolve".into(),
        )]];
        content.sections.push(bridge);
        content.variations.push(opal_model::Variation {
            id: "default".into(),
            name: "Default".into(),
            order: Some(vec!["v1".into(), "c".into(), "b".into(), "c".into()]),
            overrides: std::collections::BTreeMap::default(),
            key: None,
            languages: Vec::new(),
            extra: opal_model::Extra::new(),
        });
    }
    let copy = "songs/amazing-grace (conflicted copy 2026-11-29).opal";
    fixture.write(copy, theirs.to_canonical_bytes());
    refresh(&fixture, &mut library, &[copy]);

    library
        .resolve_conflict(
            &original.id,
            &Resolution::AddAsVariation {
                from: copy.into(),
                into: "songs/amazing-grace.opal".into(),
                name: Some("Modern".into()),
            },
        )
        .unwrap();
    assert_eq!(library.conflicts(), []);
    let merged = library.read_item(&original.id).unwrap();
    assert_eq!(merged.issues.iter().filter(|i| i.is_error()).count(), 0);
    let content = merged.item.body.lyrics().unwrap();
    let ids: Vec<&str> = content.sections.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["v1", "c", "b"]);
    let names: Vec<&str> = content.variations.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["Amazing Grace", "Modern"]);
    let modern = &content.variations[1];
    assert_eq!(modern.id.as_str(), "modern");
    assert_eq!(modern.order.as_ref().unwrap().len(), 4);
    // Verse 1 differs, so the variation overrides it; the chorus is shared.
    assert_eq!(
        modern
            .overrides
            .keys()
            .map(opal_model::SectionId::as_str)
            .collect::<Vec<_>>(),
        ["v1"]
    );
    // The default arrangement is what it was.
    let default = merged.item.resolve(None, None).unwrap();
    assert_eq!(default.slides.len(), 2);
    assert!(!fixture.file(copy).exists());
}

#[test]
fn resolutions_name_files_in_the_conflict() {
    let (fixture, mut library, item) = with_song("bad-resolution");
    assert!(
        library
            .resolve_conflict(&item.id, &Resolution::KeepOne { keep: "x".into() })
            .is_err()
    );
    let copy = "songs/amazing-grace 2.opal";
    fixture.write(copy, edited(&item, "Theirs"));
    refresh(&fixture, &mut library, &[copy]);
    assert!(
        library
            .resolve_conflict(
                &item.id,
                &Resolution::KeepSeparate {
                    file: "songs/other.opal".into()
                }
            )
            .is_err()
    );
}

#[test]
fn watcher_reports_external_changes() {
    let (fixture, mut library, item) = with_song("watcher");
    let (sender, batches) = std::sync::mpsc::channel();
    let _watcher = Watcher::start(library.root(), Duration::from_millis(100), move |batch| {
        let _ = sender.send(batch);
    })
    .unwrap();
    // Some platforms take a moment to start watching.
    std::thread::sleep(Duration::from_millis(300));
    fixture.write(
        "songs/amazing-grace.opal",
        edited(&item, "From the watcher"),
    );

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let batch = batches
            .recv_timeout(left)
            .expect("the watcher reported the change");
        match batch {
            Batch::Paths(paths) => {
                library.refresh(&paths);
            }
            Batch::Rescan => {
                library.rescan();
            }
        }
        if library.entry(&item.id).unwrap().summary.title == "From the watcher" {
            break;
        }
    }
}
