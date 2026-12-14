//! Copy to library: outcomes, history, arrangements and lookalikes.

use opal_library::transfer::{
    ArrangementKeep, CopyChoices, CopyOutcome, CopyResult, copy_items, differing_arrangements,
};

use crate::support::{Fixture, TempDir, song};

fn copied(result: CopyResult) -> Vec<CopyOutcome> {
    match result {
        CopyResult::Copied { items, .. } => items.into_iter().map(|item| item.outcome).collect(),
        CopyResult::Lookalikes(found) => panic!("unexpected lookalikes: {found:?}"),
        CopyResult::ArrangementsDiffer(found) => panic!("unexpected arrangements: {found:?}"),
    }
}

#[test]
fn copies_add_then_match_then_add_versions() {
    let home = Fixture::new("transfer-home");
    let shared = Fixture::new("transfer-shared");
    let staging = TempDir::new("transfer-staging");
    let mut source = home.create();
    let mut target = shared.create();
    source.set_contributor(Some("Grace Lee".into()));
    target.set_contributor(Some("Office".into()));
    let item = song("Morning song", "Amber river");
    let id = item.id;
    source.save_item(item).unwrap();

    let first = copy_items(
        &source,
        &mut target,
        &[id],
        None,
        "My library",
        &staging.0,
        &CopyChoices::default(),
    )
    .unwrap();
    assert_eq!(copied(first), [CopyOutcome::Added]);
    let there = target.read_item(&id).unwrap().item;
    let history = there.history.unwrap();
    assert_eq!(
        history.by.as_deref(),
        Some("Grace Lee"),
        "who made it stays"
    );
    let from = history.copied.unwrap();
    assert_eq!(from.from, "My library");
    assert_eq!(from.by.as_deref(), Some("Office"));

    let again = copy_items(
        &source,
        &mut target,
        &[id],
        None,
        "My library",
        &staging.0,
        &CopyChoices::default(),
    )
    .unwrap();
    assert_eq!(copied(again), [CopyOutcome::AlreadyCurrent]);

    let mut changed = source.read_item(&id).unwrap().item;
    changed.title = "Morning has broken".into();
    source.save_item(changed).unwrap();
    let newer = copy_items(
        &source,
        &mut target,
        &[id],
        None,
        "My library",
        &staging.0,
        &CopyChoices::default(),
    )
    .unwrap();
    assert_eq!(copied(newer), [CopyOutcome::AddedVersion]);
    assert_eq!(
        target.read_item(&id).unwrap().item.title,
        "Morning has broken"
    );
    assert!(!staging.0.exists(), "the staging folder is cleared");
}

#[test]
fn a_lookalike_stops_the_copy_until_added_anyway() {
    let home = Fixture::new("transfer-look-home");
    let shared = Fixture::new("transfer-look-shared");
    let staging = TempDir::new("transfer-look-staging");
    let source_library = home.create();
    let mut source = source_library;
    let mut target = shared.create();
    let mine = song("Amazing grace", "How sweet the sound");
    let id = mine.id;
    source.save_item(mine).unwrap();
    target
        .save_item(song("Amazing Grace", "That saved a wretch"))
        .unwrap();

    let stopped = copy_items(
        &source,
        &mut target,
        &[id],
        None,
        "Home",
        &staging.0,
        &CopyChoices::default(),
    )
    .unwrap();
    let CopyResult::Lookalikes(found) = stopped else {
        panic!("expected a lookalike");
    };
    assert_eq!(found.len(), 1);
    assert!(!found[0].same_ccli);
    assert!(target.read_item(&id).is_err(), "nothing was copied");

    let added = copy_items(
        &source,
        &mut target,
        &[id],
        None,
        "Home",
        &staging.0,
        &CopyChoices {
            add_anyway: true,
            ..CopyChoices::default()
        },
    )
    .unwrap();
    assert_eq!(copied(added), [CopyOutcome::Added]);
}

#[test]
fn compare_lists_what_each_library_lacks() {
    let home = Fixture::new("compare-home");
    let shared = Fixture::new("compare-shared");
    let mut mine = home.create();
    let mut theirs = shared.create();
    theirs.set_contributor(Some("Office".into()));
    let both = song("Amazing grace", "How sweet the sound");
    mine.save_item(both.clone()).unwrap();
    let mut with_youth = both;
    if let Some(lyrics) = with_youth.body.lyrics_mut() {
        let mut youth = lyrics.variations.first().cloned().unwrap_or_else(|| {
            serde_json::from_value(serde_json::json!({"id": "main", "name": "Main"})).unwrap()
        });
        youth.id = opal_model::VariationId::new("youth");
        youth.name = "Youth band".into();
        lyrics.variations.push(youth);
    }
    theirs.save_item(with_youth).unwrap();
    theirs
        .save_item(song("How great thou art", "O Lord my God"))
        .unwrap();
    // Added to each separately: the same title counts as there.
    mine.save_item(song("Be still my soul", "The Lord is on thy side"))
        .unwrap();
    theirs
        .save_item(song("Be Still My Soul", "The Lord is on thy side"))
        .unwrap();

    let only_theirs = opal_library::compare::missing(&theirs, &mine);
    let rows: Vec<(&str, Option<&str>)> = only_theirs
        .iter()
        .map(|row| (row.title.as_str(), row.arrangement.as_deref()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Amazing grace", Some("Youth band")),
            ("How great thou art", None)
        ]
    );
    assert_eq!(only_theirs[1].by.as_deref(), Some("Office"));
    assert!(only_theirs[1].size > 0);
    assert_eq!(opal_library::compare::missing(&mine, &theirs).len(), 0);
}

#[test]
fn a_chosen_version_is_copied_alone() {
    let home = Fixture::new("transfer-version-home");
    let shared = Fixture::new("transfer-version-shared");
    let staging = TempDir::new("transfer-version-staging");
    let mut source = home.create();
    let mut target = shared.create();
    source.set_contributor(Some("Grace Lee".into()));
    let item = song("Morning song", "Amber river");
    let id = item.id;
    source.save_item(item).unwrap();
    source.set_contributor(Some("Tom Walker".into()));
    let mut changed = source.read_item(&id).unwrap().item;
    changed.title = "Morning has broken".into();
    source.save_item(changed).unwrap();
    let graces = source
        .versions(&id)
        .into_iter()
        .find(|version| {
            version
                .history
                .as_ref()
                .and_then(|history| history.by.as_deref())
                == Some("Grace Lee")
        })
        .expect("Grace Lee’s version is kept")
        .file;

    let result = copy_items(
        &source,
        &mut target,
        &[id],
        Some(&graces),
        "My library",
        &staging.0,
        &CopyChoices::default(),
    )
    .unwrap();
    assert_eq!(copied(result), [CopyOutcome::Added]);
    let there = target.read_item(&id).unwrap().item;
    assert_eq!(
        there.title, "Morning song",
        "the chosen version, not the current one"
    );
    assert_eq!(
        there.history.and_then(|history| history.by).as_deref(),
        Some("Grace Lee")
    );
    assert_eq!(target.versions(&id).len(), 1, "no earlier history travels");

    let other = song("Evening song", "Grey sea");
    let other_id = other.id;
    source.save_item(other).unwrap();
    assert!(
        copy_items(
            &source,
            &mut target,
            &[id, other_id],
            Some(&graces),
            "My library",
            &staging.0,
            &CopyChoices::default(),
        )
        .is_err(),
        "a version is for one item"
    );
}

/// A song with arrangement "youth" named "Youth band", in `key`, showing
/// its one verse `times` times.
fn with_youth(item: &opal_model::Item, key: &str, times: usize) -> opal_model::Item {
    let mut item = item.clone();
    if let Some(lyrics) = item.body.lyrics_mut() {
        let youth: opal_model::Variation = serde_json::from_value(serde_json::json!({
            "id": "youth",
            "name": "Youth band",
            "key": key,
            "order": vec!["v1"; times],
        }))
        .unwrap();
        lyrics.variations.retain(|v| v.id.as_str() != "youth");
        lyrics.variations.push(youth);
    }
    item
}

fn youth_of(
    library: &opal_library::Library,
    id: &opal_model::ItemId,
) -> Vec<(String, Option<String>)> {
    let item = library.read_item(id).unwrap().item;
    item.body
        .lyrics()
        .unwrap()
        .variations
        .iter()
        .filter(|v| v.name.starts_with("Youth band"))
        .map(|v| (v.name.clone(), v.key.clone()))
        .collect()
}

#[test]
fn an_arrangement_that_differs_waits_for_a_choice() {
    let home = Fixture::new("transfer-arrangement-home");
    let shared = Fixture::new("transfer-arrangement-shared");
    let staging = TempDir::new("transfer-arrangement-staging");
    let mut source = home.create();
    let mut target = shared.create();
    let base = song("Amazing Grace", "How sweet the sound");
    let id = base.id;
    target.save_item(with_youth(&base, "G", 2)).unwrap();
    source.save_item(with_youth(&base, "A", 3)).unwrap();

    let found = differing_arrangements(&source, &target, &[id], None).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].arrangement, "youth");
    assert_eq!(found[0].mine.key.as_deref(), Some("G"));
    assert_eq!(found[0].copied.key.as_deref(), Some("A"));
    assert_eq!(found[0].copied.order, ["v1", "v1", "v1"]);

    let stopped = copy_items(
        &source,
        &mut target,
        &[id],
        None,
        "Home",
        &staging.0,
        &CopyChoices::default(),
    )
    .unwrap();
    assert!(matches!(stopped, CopyResult::ArrangementsDiffer(ref rows) if rows.len() == 1));
    assert_eq!(
        youth_of(&target, &id),
        [("Youth band".into(), Some("G".into()))]
    );

    let choose = |keep| CopyChoices {
        arrangements: [((id, "youth".to_owned()), keep)].into(),
        ..CopyChoices::default()
    };
    copied(
        copy_items(
            &source,
            &mut target,
            &[id],
            None,
            "Home",
            &staging.0,
            &choose(ArrangementKeep::Mine),
        )
        .unwrap(),
    );
    assert_eq!(
        youth_of(&target, &id),
        [("Youth band".into(), Some("G".into()))]
    );

    copied(
        copy_items(
            &source,
            &mut target,
            &[id],
            None,
            "Home",
            &staging.0,
            &choose(ArrangementKeep::Both),
        )
        .unwrap(),
    );
    assert_eq!(
        youth_of(&target, &id),
        [
            ("Youth band".into(), Some("G".into())),
            ("Youth band (from Home)".into(), Some("A".into()))
        ]
    );

    target.save_item(with_youth(&base, "G", 2)).unwrap();
    copied(
        copy_items(
            &source,
            &mut target,
            &[id],
            None,
            "Home",
            &staging.0,
            &choose(ArrangementKeep::Copied),
        )
        .unwrap(),
    );
    assert_eq!(
        youth_of(&target, &id),
        [("Youth band".into(), Some("A".into()))]
    );
}
