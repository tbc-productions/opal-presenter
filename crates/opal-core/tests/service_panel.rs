//! The Service panel's commands, through the core: entries with their own
//! titles, several entries removed or moved as one change, slides shown
//! under entries, and list keys among the shortcuts.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddServiceHeading, AddToService, ApiError, CollapseEntries, CreateLibrary, Event,
    ExpandEntries, GetServiceState, MoveInService, NewService, RemoveFromService, SaveItem,
    SetServiceEntry, SetShortcuts, Undo,
};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::{Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-service-panel-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(opal_model::real_path::real_path(&dir).unwrap())
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A core with a new library, and the folders it lives in.
struct Setup {
    core: CoreHandle,
    dir: TempDir,
    _cache: TempDir,
}

impl Setup {
    async fn new(name: &str) -> Self {
        let dir = TempDir::new(name);
        let cache = TempDir::new(&format!("{name}-cache"));
        let core = CoreBuilder::new()
            .library_cache_dir(&cache.0)
            .library_watching(false, opal_library::watch::DEBOUNCE)
            .spawn();
        core.dispatch(CreateLibrary {
            path: dir.0.join("Library").to_string_lossy().into_owned(),
            name: "Church".into(),
        })
        .await
        .unwrap();
        Self {
            core,
            dir,
            _cache: cache,
        }
    }

    async fn song(&self, title: &str, words: &str) -> String {
        let receipt = self
            .core
            .dispatch(SaveItem {
                item: song(title, words),
            })
            .await
            .unwrap();
        receipt
            .events
            .iter()
            .find_map(|event| match event {
                Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                _ => None,
            })
            .expect("the song was added")
    }

    /// A new service holding `items`, and its entries' ids.
    async fn service(&self, items: &[&str]) -> Vec<String> {
        self.core
            .dispatch(NewService {
                title: Some("Sunday".into()),
                date: None,
            })
            .await
            .unwrap();
        for item in items {
            self.core
                .dispatch(AddToService {
                    item: (*item).to_owned(),
                    variation: None,
                    at: None,
                    others: Vec::new(),
                })
                .await
                .unwrap();
        }
        self.state()
            .await
            .entries
            .into_iter()
            .map(|e| e.id)
            .collect()
    }

    async fn state(&self) -> opal_api::ServiceInfo {
        self.core
            .ask(GetServiceState {})
            .await
            .unwrap()
            .service
            .unwrap()
    }

    async fn titles(&self) -> Vec<String> {
        self.state()
            .await
            .entries
            .into_iter()
            .map(|e| e.title)
            .collect()
    }
}

fn song(title: &str, words: &str) -> Value {
    json!({
        "kind": "song",
        "title": title,
        "content": {"sections": [{"id": "v1", "type": "verse", "slides": [[words]]}]}
    })
}

/// A change to `entry` that changes nothing yet.
fn change(entry: &str) -> SetServiceEntry {
    SetServiceEntry {
        entry: entry.to_owned(),
        notes: None,
        length: None,
        variation: None,
        title: None,
        advance: None,
        looped: None,
        theme: None,
        transition: None,
        transition_seconds: None,
        transition_direction: None,
        item_transition: None,
        item_transition_seconds: None,
        item_transition_direction: None,
        start: None,
        end: None,
        verse_layout: None,
        passage_reference: None,
        passage_bible: None,
        second_bible: None,
    }
}

/// Service properties: a new title set and kept (OK) stays, through
/// another change to the entry, saving and opening the service again.
#[tokio::test]
async fn a_title_set_in_properties_stays() {
    use opal_api::{OpenService, SaveServiceAs};

    let setup = Setup::new("properties-title").await;
    let core = &setup.core;
    let grace = setup.song("Amazing Grace", "Amazing grace").await;
    let entries = setup.service(&[&grace]).await;
    let entry = &entries[0];
    core.dispatch(SetServiceEntry {
        title: Some("Opening song".into()),
        ..change(entry)
    })
    .await
    .unwrap();
    // OK also sends the notes still being typed.
    core.dispatch(SetServiceEntry {
        notes: Some("Two verses".into()),
        ..change(entry)
    })
    .await
    .unwrap();
    assert_eq!(setup.titles().await, ["Opening song"]);

    let path = setup.dir.0.join("Sunday.opal-service");
    core.dispatch(SaveServiceAs {
        path: path.to_string_lossy().into_owned(),
        without_media: false,
    })
    .await
    .unwrap();
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(OpenService {
        path: path.to_string_lossy().into_owned(),
    })
    .await
    .unwrap();
    let shown = &setup.state().await.entries[0];
    assert_eq!(shown.title, "Opening song");
    assert_eq!(shown.original_title.as_deref(), Some("Amazing Grace"));
}

#[tokio::test]
async fn an_entry_takes_its_own_title_and_gives_it_back() {
    let setup = Setup::new("titles").await;
    let core = &setup.core;
    let grace = setup.song("Amazing Grace", "Amazing grace").await;
    let entries = setup.service(&[&grace]).await;
    let entry = &entries[0];

    core.dispatch(SetServiceEntry {
        title: Some("  Opening song ".into()),
        ..change(entry)
    })
    .await
    .unwrap();
    let shown = &setup.state().await.entries[0];
    assert_eq!(shown.title, "Opening song");
    assert_eq!(shown.original_title.as_deref(), Some("Amazing Grace"));
    assert!(!setup.state().await.saved);

    // The library's title follows the song; the entry keeps its own.
    let mut renamed = song("Amazing Grace (My Chains)", "Amazing grace");
    renamed["id"] = json!(grace);
    core.dispatch(SaveItem { item: renamed }).await.unwrap();
    let shown = &setup.state().await.entries[0];
    assert_eq!(shown.title, "Opening song");
    assert_eq!(
        shown.original_title.as_deref(),
        Some("Amazing Grace (My Chains)")
    );

    // Empty takes its own title away: it shows the title it was added
    // with, and says what the song is called now.
    core.dispatch(SetServiceEntry {
        title: Some(String::new()),
        ..change(entry)
    })
    .await
    .unwrap();
    let shown = &setup.state().await.entries[0];
    assert_eq!(shown.title, "Amazing Grace");
    assert_eq!(
        shown.original_title.as_deref(),
        Some("Amazing Grace (My Chains)")
    );
    // The song's own title now is no longer a title of its own.
    core.dispatch(SetServiceEntry {
        title: Some("Amazing Grace (My Chains)".into()),
        ..change(entry)
    })
    .await
    .unwrap();
    let shown = &setup.state().await.entries[0];
    assert_eq!(shown.title, "Amazing Grace (My Chains)");
    assert_eq!(shown.original_title, None);
    core.dispatch(Undo {}).await.unwrap();

    // Undo puts the entry's own title back.
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(setup.titles().await, ["Opening song"]);

    // A heading's title is its words, and it keeps some.
    core.dispatch(AddServiceHeading {
        title: "Sermon".into(),
        at: None,
    })
    .await
    .unwrap();
    let heading = setup.state().await.entries[1].id.clone();
    core.dispatch(SetServiceEntry {
        title: Some("Message".into()),
        ..change(&heading)
    })
    .await
    .unwrap();
    core.dispatch(SetServiceEntry {
        title: Some("   ".into()),
        ..change(&heading)
    })
    .await
    .unwrap();
    let state = setup.state().await;
    assert_eq!(state.entries[1].title, "Message");
    assert_eq!(state.entries[1].original_title, None);
}

#[tokio::test]
async fn several_entries_go_or_move_as_one_change() {
    let setup = Setup::new("several").await;
    let core = &setup.core;
    let mut songs = Vec::new();
    for title in ["A", "B", "C", "D", "E"] {
        songs.push(setup.song(title, title).await);
    }
    let ids: Vec<&str> = songs.iter().map(String::as_str).collect();
    let entries = setup.service(&ids).await;

    // B and D go to the top together, in running order (named in any
    // order, one of them twice).
    core.dispatch(MoveInService {
        entry: entries[3].clone(),
        to: 0,
        others: vec![entries[1].clone(), entries[3].clone()],
    })
    .await
    .unwrap();
    assert_eq!(setup.titles().await, ["B", "D", "A", "C", "E"]);
    // Down one place: after A, counted without them.
    core.dispatch(MoveInService {
        entry: entries[1].clone(),
        to: 1,
        others: vec![entries[3].clone()],
    })
    .await
    .unwrap();
    assert_eq!(setup.titles().await, ["A", "B", "D", "C", "E"]);
    // Past the end goes to the end.
    core.dispatch(MoveInService {
        entry: entries[0].clone(),
        to: 99,
        others: vec![entries[2].clone()],
    })
    .await
    .unwrap();
    assert_eq!(setup.titles().await, ["B", "D", "E", "A", "C"]);

    // Three go at once, and one undo brings all three back where they
    // were.
    core.dispatch(RemoveFromService {
        entry: entries[4].clone(),
        others: vec![entries[0].clone(), entries[1].clone()],
    })
    .await
    .unwrap();
    assert_eq!(setup.titles().await, ["D", "C"]);
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(setup.titles().await, ["B", "D", "E", "A", "C"]);

    // An entry the service doesn't have changes nothing.
    let missing = core
        .dispatch(RemoveFromService {
            entry: entries[0].clone(),
            others: vec!["nowhere".into()],
        })
        .await;
    assert!(matches!(missing, Err(ApiError::EntryNotFound { .. })));
    assert_eq!(setup.titles().await.len(), 5);
}

#[tokio::test]
async fn entries_show_and_hide_their_slides() {
    let setup = Setup::new("expand").await;
    let core = &setup.core;
    let grace = setup.song("Amazing Grace", "Amazing grace").await;
    let vision = setup.song("Be Thou My Vision", "Be thou my vision").await;
    let entries = setup.service(&[&grace, &vision]).await;
    core.dispatch(AddServiceHeading {
        title: "Sermon".into(),
        at: None,
    })
    .await
    .unwrap();
    let expanded = || async {
        setup
            .state()
            .await
            .entries
            .iter()
            .map(|e| e.expanded)
            .collect::<Vec<_>>()
    };

    let receipt = core
        .dispatch(ExpandEntries {
            entries: vec![entries[1].clone()],
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::EntriesExpanded {
            expanded: vec![entries[1].clone()]
        }]
    );
    assert_eq!(expanded().await, [false, true, false]);
    // Every entry, but not the heading, which has no slides; showing
    // slides changes nothing to save.
    core.dispatch(ExpandEntries { entries: vec![] })
        .await
        .unwrap();
    assert_eq!(expanded().await, [true, true, false]);
    core.dispatch(CollapseEntries {
        entries: vec![entries[0].clone()],
    })
    .await
    .unwrap();
    assert_eq!(expanded().await, [false, true, false]);
    // Nothing new: no event.
    let receipt = core
        .dispatch(CollapseEntries {
            entries: vec![entries[0].clone()],
        })
        .await
        .unwrap();
    assert_eq!(receipt.events, [] as [Event; 0]);
    core.dispatch(CollapseEntries { entries: vec![] })
        .await
        .unwrap();
    assert_eq!(expanded().await, [false, false, false]);
    assert!(
        core.dispatch(ExpandEntries {
            entries: vec!["nowhere".into()],
        })
        .await
        .is_err()
    );

    // A new service starts with every entry's slides hidden.
    core.dispatch(ExpandEntries { entries: vec![] })
        .await
        .unwrap();
    setup.service(&[&grace]).await;
    assert_eq!(expanded().await, [false]);
}

#[tokio::test]
async fn list_keys_change_like_commands() {
    let setup = Setup::new("keys").await;
    let core = &setup.core;
    core.dispatch(SetShortcuts {
        command: "list.rename".into(),
        keys: Some(vec!["Enter".into()]),
    })
    .await
    .unwrap();
    let settings = core.ask(opal_api::GetSettings {}).await.unwrap();
    assert_eq!(settings.shortcuts["list.rename"], ["Enter"]);
    assert!(
        core.dispatch(SetShortcuts {
            command: "list.nothing".into(),
            keys: None,
        })
        .await
        .is_err()
    );
}

#[tokio::test]
async fn an_entry_keeps_words_of_its_own_for_this_service() {
    use opal_api::{GetEditorState, GetEntryItem, GetEntrySlides, OpenEditor};

    let setup = Setup::new("words").await;
    let core = &setup.core;
    let grace = setup.song("Amazing Grace", "Amazing grace").await;
    let entries = setup.service(&[&grace, &grace]).await;
    let (ours, other) = (&entries[0], &entries[1]);

    // The entry's item, changed for this service only.
    let mut item = core
        .ask(GetEntryItem {
            entry: ours.clone(),
        })
        .await
        .unwrap()
        .item;
    item["content"]["sections"][0]["slides"][0][0] = json!("Amazing grace, sung softly");
    core.dispatch(opal_api::EditHere {
        entry: ours.clone(),
        item,
    })
    .await
    .unwrap();
    let slides = |entry: &String| {
        let entry = entry.clone();
        async move { core.ask(GetEntrySlides { entry }).await.unwrap().slides }
    };
    assert_eq!(slides(ours).await, ["Amazing grace, sung softly"]);
    assert_eq!(slides(other).await, ["Amazing grace"]);
    let state = setup.state().await;
    assert!(state.entries[0].own_copy && !state.entries[1].own_copy);
    assert!(!state.saved);
    // The library's song is as it was.
    let library = core
        .ask(opal_api::GetItem { id: grace.clone() })
        .await
        .unwrap()
        .item;
    assert_eq!(
        library["content"]["sections"][0]["slides"][0][0],
        "Amazing grace"
    );

    // Saving the library's song (the service follows song edits) leaves
    // the entry's own words alone, and changes the other entry.
    let mut changed = song("Amazing Grace", "Amazing grace, how sweet");
    changed["id"] = json!(grace);
    core.dispatch(SaveItem { item: changed }).await.unwrap();
    assert_eq!(slides(ours).await, ["Amazing grace, sung softly"]);
    assert_eq!(slides(other).await, ["Amazing grace, how sweet"]);

    // The editor opens on the entry's words, for that entry only.
    core.dispatch(OpenEditor {
        id: grace.clone(),
        entry: Some(ours.clone()),
    })
    .await
    .unwrap();
    let editor = core.ask(GetEditorState {}).await.unwrap();
    assert_eq!(editor.entry.as_deref(), Some(ours.as_str()));
    assert!(
        core.dispatch(OpenEditor {
            id: grace.clone(),
            entry: Some("nowhere".into()),
        })
        .await
        .is_err()
    );

    // Back to the library's words; undo brings the entry's own back.
    core.dispatch(opal_api::UseLibraryCopy {
        entry: ours.clone(),
    })
    .await
    .unwrap();
    assert_eq!(slides(ours).await, ["Amazing grace, how sweet"]);
    assert!(!setup.state().await.entries[0].own_copy);
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(slides(ours).await, ["Amazing grace, sung softly"]);

    // Only songs and custom slides have words to change.
    core.dispatch(AddServiceHeading {
        title: "Sermon".into(),
        at: None,
    })
    .await
    .unwrap();
    let heading = setup.state().await.entries[2].id.clone();
    assert!(core.ask(GetEntryItem { entry: heading }).await.is_err());
}

/// The id of the item a receipt's events say was added.
fn added(receipt: &opal_api::Receipt) -> String {
    receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("an item was added")
}

#[tokio::test]
async fn entries_say_what_is_wrong_with_them() {
    use opal_api::IssueSeverity;
    let setup = Setup::new("problems").await;
    let core = &setup.core;
    let kept = setup.song("Harbour Lights", "Lanterns on the water").await;
    let gone = setup.song("Ferry Song", "Ropes along the jetty").await;
    // A picture whose stored file the library doesn't have.
    let asset = format!("blake3:{}", "ab".repeat(32));
    let picture = added(
        &core
            .dispatch(SaveItem {
                item: json!({
                    "kind": "media",
                    "title": "Lost picture",
                    "content": {"type": "image", "asset": asset, "fileName": "Lost.png"},
                    "assets": [{"path": "media/Lost.png", "blake3": "ab".repeat(32)}]
                }),
            })
            .await
            .unwrap(),
    );
    let theme = added(
        &core
            .dispatch(opal_api::NewTheme {
                title: "Evening".into(),
                starter: None,
            })
            .await
            .unwrap(),
    );
    let entries = setup.service(&[&kept, &gone, &picture]).await;
    core.dispatch(SetServiceEntry {
        theme: Some(theme.clone()),
        ..change(&entries[0])
    })
    .await
    .unwrap();

    // The songs are there; the picture's file isn't.
    let shown = setup.state().await.entries;
    assert_eq!(shown[0].problem, None);
    assert_eq!(shown[1].problem, None);
    let lost = shown[2].problem.as_ref().expect("the file is missing");
    assert_eq!(lost.severity, IssueSeverity::Error);
    assert_eq!(lost.problem.fluent_id, "service-entry-file-missing");

    // A song taken out of the library can't be shown; a theme taken out
    // leaves its entry showing with the usual one.
    core.dispatch(opal_api::DeleteItem {
        id: gone,
        others: Vec::new(),
    })
    .await
    .unwrap();
    core.dispatch(opal_api::DeleteItem {
        id: theme,
        others: Vec::new(),
    })
    .await
    .unwrap();
    let shown = setup.state().await.entries;
    let missing = shown[1].problem.as_ref().expect("the song is gone");
    assert_eq!(missing.severity, IssueSeverity::Error);
    assert_eq!(missing.problem.fluent_id, "service-entry-item-missing");
    let themed = shown[0].problem.as_ref().expect("the theme is gone");
    assert_eq!(themed.severity, IssueSeverity::Warning);
    assert_eq!(themed.problem.fluent_id, "service-entry-theme-missing");
}

/// A song with these arrangements, as (id, name).
fn arranged(title: &str, arrangements: &[(&str, &str)]) -> Value {
    let variations: Vec<Value> = arrangements
        .iter()
        .map(|(id, name)| json!({"id": id, "name": name, "order": ["v1"]}))
        .collect();
    json!({
        "kind": "song",
        "title": title,
        "content": {
            "sections": [{"id": "v1", "type": "verse", "slides": [["Words"]]}],
            "variations": variations,
        }
    })
}

#[tokio::test]
async fn entries_name_their_arrangement_unless_it_is_the_default() {
    let setup = Setup::new("arrangement-names").await;
    let mut ids = Vec::new();
    for item in [
        arranged("One", &[("default", "Default")]),
        arranged("Two", &[("default", "Default"), ("sunday", "Sunday 6 Dec")]),
    ] {
        let receipt = setup.core.dispatch(SaveItem { item }).await.unwrap();
        ids.extend(receipt.events.iter().find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        }));
    }
    let (one, two) = (&ids[0], &ids[1]);
    let entries = setup.service(&[one, one, two, two, two]).await;
    for (at, variation) in [(1, "default"), (3, "default"), (4, "sunday")] {
        setup
            .core
            .dispatch(SetServiceEntry {
                variation: Some(variation.into()),
                ..change(&entries[at])
            })
            .await
            .unwrap();
    }

    // The default arrangement (a song's first, so also its only one) is
    // never named, chosen or not; any other is.
    let names: Vec<Option<String>> = setup
        .state()
        .await
        .entries
        .into_iter()
        .map(|e| e.variation_name)
        .collect();
    assert_eq!(
        names,
        [None, None, None, None, Some("Sunday 6 Dec".to_owned()),]
    );

    // An arrangement that isn't in the song any more can't be shown.
    setup
        .core
        .dispatch(SetServiceEntry {
            variation: Some("gone".into()),
            ..change(&entries[4])
        })
        .await
        .unwrap();
    let shown = setup.state().await.entries;
    assert_eq!(shown[4].variation_name, None);
    let lost = shown[4].problem.as_ref().expect("the arrangement is gone");
    assert_eq!(lost.problem.fluent_id, "service-entry-variation-missing");
}

/// What `HistoryChanged` in a receipt says undo and redo would do.
fn history(events: &[Event]) -> Option<(Option<String>, Option<String>)> {
    events.iter().rev().find_map(|event| match event {
        Event::HistoryChanged { undo, redo } => Some((undo.clone(), redo.clone())),
        _ => None,
    })
}

/// The Service panel's Undo and Redo buttons follow `HistoryChanged`: each
/// change to the service (its notes, theme, title, order) can be undone and
/// redone, and says so.
#[tokio::test]
async fn every_service_change_can_be_undone_and_redone() {
    let setup = Setup::new("undo-buttons").await;
    let core = &setup.core;
    let a = setup.song("A", "a").await;
    let b = setup.song("B", "b").await;
    let entries = setup.service(&[&a, &b]).await;
    let notes = core
        .dispatch(SetServiceEntry {
            notes: Some("Band drops out".into()),
            ..change(&entries[0])
        })
        .await
        .unwrap();
    assert_eq!(
        history(&notes.events),
        Some((Some("service.set_entry".into()), None))
    );
    let theme = core
        .dispatch(opal_api::SetServiceTheme {
            theme: None,
            bible: false,
        })
        .await;
    assert_eq!(
        history(&theme.unwrap().events)
            .and_then(|(undo, _)| undo)
            .as_deref(),
        Some("service.set_theme")
    );
    core.dispatch(MoveInService {
        entry: entries[1].clone(),
        to: 0,
        others: Vec::new(),
    })
    .await
    .unwrap();
    assert_eq!(setup.titles().await, ["B", "A"]);

    let undone = core.dispatch(Undo {}).await.unwrap();
    assert_eq!(setup.titles().await, ["A", "B"]);
    assert_eq!(
        history(&undone.events)
            .and_then(|(_, redo)| redo)
            .as_deref(),
        Some("service.move")
    );
    // The theme, then the notes.
    core.dispatch(Undo {}).await.unwrap();
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(setup.state().await.entries[0].notes, None);
    let redone = core.dispatch(opal_api::Redo {}).await.unwrap();
    assert_eq!(
        setup.state().await.entries[0].notes.as_deref(),
        Some("Band drops out")
    );
    assert_eq!(
        history(&redone.events),
        Some((
            Some("service.set_entry".into()),
            Some("service.set_theme".into())
        ))
    );
}
