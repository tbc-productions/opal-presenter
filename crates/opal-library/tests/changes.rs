//! What’s new in a shared library.

use std::time::{Duration, SystemTime};

use opal_library::changes::{Change, since};

use crate::support::{Fixture, song};

/// A moment after everything saved so far. Versions arrive by the
/// library’s clock, which moves past it; file times are real, and later
/// still, so every item file is read and the unchanged ones drop out.
fn look(fixture: &Fixture) -> SystemTime {
    let now = fixture.clock.now() + Duration::from_secs(1);
    fixture.clock.advance(Duration::from_secs(2));
    now
}

#[test]
fn whats_new_lists_what_others_changed_since_looking() {
    let fixture = Fixture::new("changes");
    let mut library = fixture.create();
    library.set_contributor(Some("Grace Lee".into()));
    let kept = song("Amazing grace", "How sweet the sound");
    let kept_id = kept.id;
    library.save_item(kept).unwrap();
    for n in 0..50 {
        library
            .save_item(song(&format!("Song {n:02}"), "Words"))
            .unwrap();
    }
    let first = look(&fixture);
    assert_eq!(since(&fixture.root(), first, Some("Me")), [], "first look");

    // Someone else adds a song and changes another.
    library.set_contributor(Some("Mia Thompson".into()));
    library
        .save_item(song("How great thou art", "O Lord my God"))
        .unwrap();
    let mut changed = library.read_item(&kept_id).unwrap().item;
    changed.title = "Amazing grace (my chains are gone)".into();
    library.save_item(changed).unwrap();
    let rows = since(&fixture.root(), first, Some("Me"));
    let shown: Vec<(&str, &Change, Option<&str>)> = rows
        .iter()
        .map(|row| (row.title.as_str(), &row.change, row.by.as_deref()))
        .collect();
    assert_eq!(
        shown,
        [
            (
                "Amazing grace (my chains are gone)",
                &Change::Updated,
                Some("Mia Thompson")
            ),
            ("How great thou art", &Change::New, Some("Mia Thompson")),
        ]
    );
    assert!(rows.iter().all(|row| row.size > 0));
    // What this person saved isn’t new to them.
    assert_eq!(
        since(&fixture.root(), first, Some(" mia thompson ")).len(),
        0
    );

    // Looking again clears it; a new arrangement counts on its own.
    let second = look(&fixture);
    let again = since(&fixture.root(), second, Some("Me"));
    assert_eq!(again.len(), 0, "{again:?}");
    let mut arranged = library.read_item(&kept_id).unwrap().item;
    if let Some(lyrics) = arranged.body.lyrics_mut() {
        let mut youth = lyrics.variations.first().cloned().unwrap_or_else(|| {
            serde_json::from_value(serde_json::json!({"id": "main", "name": "Main"})).unwrap()
        });
        youth.id = opal_model::VariationId::new("youth");
        youth.name = "Youth band".into();
        lyrics.variations.push(youth);
    }
    library.set_contributor(Some("Daniel Okafor".into()));
    library.save_item(arranged).unwrap();
    let rows = since(&fixture.root(), second, Some("Me"));
    let shown: Vec<&Change> = rows.iter().map(|row| &row.change).collect();
    assert_eq!(shown, [&Change::Arrangement("Youth band".into())]);
}
