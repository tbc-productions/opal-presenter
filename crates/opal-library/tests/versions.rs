//! Kept versions of items (`.history/`): who and when, a run of saves by
//! one person, pruning, undo, copies, and versions of deleted items.

use std::time::Duration;

use opal_library::versions;
use opal_model::{Item, version_hash};

use crate::support::{Fixture, song};

fn reword(item: &Item, words: &str) -> Item {
    let mut item = item.clone();
    let lyrics = item.body.lyrics_mut().unwrap();
    lyrics.sections[0].slides = vec![vec![opal_model::Line::Text(words.to_owned())]];
    item
}

#[test]
fn a_save_records_who_and_when_and_a_version() {
    let fixture = Fixture::new("versions-first");
    let mut library = fixture.create();
    library.set_contributor(Some("  Grace Lee ".into()));
    let item = song("Morning song", "Amber river");
    let id = item.id;
    library.save_item(item).unwrap();

    let saved = library.read_item(&id).unwrap().item;
    let history = saved.history.clone().unwrap();
    assert_eq!(history.by.as_deref(), Some("Grace Lee"));
    assert!(history.at.is_some());
    assert!(history.copied.is_none());

    let kept = library.versions(&id);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].hash, version_hash(&saved));
    assert!(
        kept[0]
            .file
            .ends_with(&format!("--{}.opal", kept[0].hash.short()))
    );
    assert_eq!(library.read_version(&id, &kept[0].file).unwrap(), saved);
}

#[test]
fn a_run_of_saves_by_one_person_keeps_one_version() {
    let fixture = Fixture::new("versions-run");
    let mut library = fixture.create();
    library.set_contributor(Some("Grace Lee".into()));
    let item = song("Morning song", "Amber river");
    let id = item.id;
    library.save_item(item.clone()).unwrap();
    for words in ["Amber rivers", "Amber riverside", "Amber river bend"] {
        fixture.clock.advance(Duration::from_secs(60));
        library.save_item(reword(&item, words)).unwrap();
    }
    let kept = library.versions(&id);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(
        kept[0].hash,
        version_hash(&library.read_item(&id).unwrap().item)
    );
}

#[test]
fn people_taking_turns_each_leave_a_version_newest_first() {
    let fixture = Fixture::new("versions-turns");
    let mut library = fixture.create();
    let item = song("Morning song", "Amber river");
    let id = item.id;
    for (n, name) in ["Grace Lee", "Tom Walker", "Grace Lee", "Sarah Nguyen"]
        .iter()
        .enumerate()
    {
        library.set_contributor(Some((*name).into()));
        fixture.clock.advance(Duration::from_secs(60));
        library
            .save_item(reword(&item, &format!("Verse {n}")))
            .unwrap();
    }
    let by: Vec<_> = library
        .versions(&id)
        .into_iter()
        .map(|v| v.history.unwrap().by.unwrap())
        .collect();
    assert_eq!(by, ["Sarah Nguyen", "Grace Lee", "Tom Walker", "Grace Lee"]);
}

#[test]
fn unchanged_saves_record_nothing() {
    let fixture = Fixture::new("versions-unchanged");
    let mut library = fixture.create();
    library.set_contributor(Some("Grace Lee".into()));
    let item = song("Morning song", "Amber river");
    let id = item.id;
    library.save_item(item.clone()).unwrap();
    library.set_contributor(Some("Tom Walker".into()));
    fixture.clock.advance(Duration::from_secs(60));
    let again = library.read_item(&id).unwrap().item;
    let outcome = library.save_item(again).unwrap();
    assert_eq!(outcome.changes.len(), 0);
    assert_eq!(library.versions(&id).len(), 1);
}

#[test]
fn pruning_keeps_the_newest_and_never_the_current() {
    let fixture = Fixture::new("versions-prune");
    let mut library = fixture.create();
    library.set_history_settings(false, 3, false).unwrap();
    let item = song("Morning song", "Amber river");
    let id = item.id;
    for n in 0..6 {
        library.set_contributor(Some(
            if n % 2 == 0 {
                "Grace Lee"
            } else {
                "Tom Walker"
            }
            .into(),
        ));
        fixture.clock.advance(Duration::from_secs(60));
        library
            .save_item(reword(&item, &format!("Verse {n}")))
            .unwrap();
    }
    let kept = library.versions(&id);
    assert_eq!(kept.len(), 3);
    assert_eq!(
        kept[0].hash,
        version_hash(&library.read_item(&id).unwrap().item)
    );

    // Keeping none removes them all; who and when stay on the item.
    library.set_history_settings(false, 0, false).unwrap();
    fixture.clock.advance(Duration::from_secs(60));
    library.save_item(reword(&item, "Last")).unwrap();
    assert_eq!(library.versions(&id).len(), 0);
    assert!(library.read_item(&id).unwrap().item.history.is_some());
}

#[test]
fn undo_puts_back_a_kept_version_without_another_copy() {
    let fixture = Fixture::new("versions-undo");
    let mut library = fixture.create();
    let item = song("Morning song", "Amber river");
    let id = item.id;
    library.set_contributor(Some("Grace Lee".into()));
    library.save_item(item.clone()).unwrap();
    library.set_contributor(Some("Tom Walker".into()));
    fixture.clock.advance(Duration::from_secs(60));
    let outcome = library.save_item(reword(&item, "Quiet harbour")).unwrap();
    assert_eq!(library.versions(&id).len(), 2);

    library.undo(&outcome.edits).unwrap();
    let current = library.read_item(&id).unwrap().item;
    assert_eq!(current.history.unwrap().by.as_deref(), Some("Grace Lee"));
    assert_eq!(library.versions(&id).len(), 2);
    library.redo(&outcome.edits).unwrap();
    assert_eq!(library.versions(&id).len(), 2);
}

#[test]
fn a_copied_version_keeps_its_author_and_says_where_it_came_from() {
    let fixture = Fixture::new("versions-copied");
    let mut library = fixture.create();
    library.set_contributor(Some("Grace Lee".into()));
    let mut item = song("Morning song", "Amber river");
    item.history = Some(opal_model::ItemHistory {
        by: Some("Sarah Nguyen".into()),
        at: Some("2026-12-01T09:00:00Z".into()),
        ..opal_model::ItemHistory::default()
    });
    let id = item.id;
    library.save_copied_item(item, "St Peter’s shared").unwrap();
    let saved = library.read_item(&id).unwrap().item;
    let history = saved.history.unwrap();
    assert_eq!(history.by.as_deref(), Some("Sarah Nguyen"));
    let copied = history.copied.unwrap();
    assert_eq!(copied.from, "St Peter’s shared");
    assert_eq!(copied.by.as_deref(), Some("Grace Lee"));

    // The person who copied it saving next keeps the copy as a version.
    fixture.clock.advance(Duration::from_secs(60));
    let current = library.read_item(&id).unwrap().item;
    library
        .save_item(reword(&current, "Quiet harbour"))
        .unwrap();
    assert_eq!(library.versions(&id).len(), 2);
}

#[test]
fn versions_stay_while_an_item_is_in_the_trash_and_go_after() {
    let fixture = Fixture::new("versions-deleted");
    let mut library = fixture.create();
    let item = song("Morning song", "Amber river");
    let id = item.id;
    library.save_item(item).unwrap();
    library.delete_item(&id).unwrap();
    drop(library);
    let (library, _) = fixture.open();
    assert_eq!(library.versions(&id).len(), 1);
    drop(library);

    // Thirty-one days on, the trash is emptied and the versions go too.
    fixture.clock.advance(Duration::from_hours(31 * 24));
    let (library, _) = fixture.open();
    assert_eq!(library.versions(&id).len(), 0);
    assert!(!versions::folder(&fixture.root(), &id).exists());
}

#[test]
fn the_scan_never_lists_kept_versions() {
    let fixture = Fixture::new("versions-scan");
    let mut library = fixture.create();
    let item = song("Morning song", "Amber river");
    library.save_item(item.clone()).unwrap();
    library.set_contributor(Some("Tom Walker".into()));
    library.save_item(reword(&item, "Quiet harbour")).unwrap();
    drop(library);
    let (library, report) = fixture.open();
    assert_eq!(library.len(), 1);
    assert_eq!(library.conflicted_ids().len(), 0);
    assert!(library.unreadable().is_empty(), "{report:?}");
}

#[test]
fn each_removal_adds_a_line_to_this_computers_log() {
    let fixture = Fixture::new("versions-removals");
    let mut library = fixture.create();
    library.set_contributor(Some("Grace Lee".into()));
    let item = song("Morning song", "Amber river");
    let id = item.id;
    library.save_item(item).unwrap();

    let removed = library.delete_item(&id).unwrap();
    library.undo(&removed.edits).unwrap();
    library.set_contributor(None);
    library.delete_item(&id).unwrap();

    let log = std::fs::read_to_string(opal_library::removals::log_file(library.root())).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 2);
    let first: Vec<&str> = lines[0].split('\t').collect();
    assert_eq!(
        &first[1..],
        ["Grace Lee", "song", "Morning song", &id.to_string()]
    );
    assert!(lines[1].contains("\tUnknown\t"));
}
