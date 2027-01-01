//! Library commands through the core: events, revisions and undo.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddAsset, ApiError, CloseEditor, ConflictAction, ConflictKind, CreateLibrary, DeleteItem,
    DuplicateItem, Event, ExportPack, GetEditorState, GetItem, GetLibraryState, GetLiveState,
    ImportPack, InspectPack, ListConflicts, LoadSlides, OpenEditor, OpenLibrary, PackClash,
    PackItemChoice, Redo, Reindex, ResolveConflict, SaveItem, Search, SearchSort, Undo,
};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::{Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-library-{name}-{}-{}",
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

struct Setup {
    core: CoreHandle,
    dir: TempDir,
    _cache: TempDir,
}

impl Setup {
    /// A library with no folder watcher: most tests make their changes
    /// through the core, and every watcher adds work for the file system's
    /// event service, which slows the one test that needs it on busy CI
    /// machines.
    async fn new(name: &str) -> Self {
        Self::with_watching(name, false).await
    }

    /// A library whose folder is watched for changes made outside Opal.
    async fn watching(name: &str) -> Self {
        Self::with_watching(name, true).await
    }

    async fn with_watching(name: &str, watching: bool) -> Self {
        Self::with_builder(name, |builder| {
            builder.library_watching(watching, opal_library::watch::DEBOUNCE)
        })
        .await
    }

    /// A library whose presentations are converted by `shows`.
    async fn with_shows(name: &str, shows: std::sync::Arc<FakeShows>) -> Self {
        Self::with_builder(name, |builder| {
            builder
                .library_watching(false, opal_library::watch::DEBOUNCE)
                .show_port(shows)
        })
        .await
    }

    async fn with_builder(name: &str, build: impl FnOnce(CoreBuilder) -> CoreBuilder) -> Self {
        let dir = TempDir::new(name);
        let cache = TempDir::new(&format!("{name}-cache"));
        let core = build(CoreBuilder::new().library_cache_dir(&cache.0)).spawn();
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

    fn library(&self) -> PathBuf {
        self.dir.0.join("Library")
    }
}

fn song(title: &str) -> Value {
    json!({
        "kind": "song",
        "title": title,
        "content": {"sections": [{"id": "v1", "type": "verse", "slides": [["Amazing [G]grace"]]}]}
    })
}

fn added_id(events: &[Event]) -> String {
    events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("an item was added")
}

#[tokio::test]
async fn library_commands_need_an_open_library() {
    let core = CoreBuilder::new().spawn();
    assert_eq!(
        core.dispatch(SaveItem { item: song("x") }).await,
        Err(ApiError::NoLibrary)
    );
    let state = core.ask(GetLibraryState {}).await.unwrap();
    assert_eq!(state.library, None);
    let missing = std::env::temp_dir().join("opal-no-such-library");
    assert!(matches!(
        core.dispatch(OpenLibrary {
            path: missing.to_string_lossy().into_owned()
        })
        .await,
        Err(ApiError::NotALibrary { .. })
    ));
}

#[tokio::test]
async fn saving_reports_the_new_item_and_can_be_undone() {
    let setup = Setup::new("save").await;
    let core = &setup.core;
    let mut events = core.subscribe();

    let receipt = core
        .dispatch(SaveItem {
            item: song("Amazing Grace"),
        })
        .await
        .unwrap();
    let id = added_id(&receipt.events);
    assert!(matches!(
        &receipt.events[..],
        [
            Event::LibraryItemAdded { kind, title, path, external: false, .. },
            Event::HistoryChanged { undo: Some(undo), redo: None },
        ] if kind == "song" && title == "Amazing Grace" && path == "songs/amazing-grace.opal"
            && undo == "library.save_item"
    ));
    // Subscribers hear the same, stamped with the receipt's revision.
    let heard = events.recv().await.unwrap();
    assert_eq!(heard.revision, receipt.revision);
    assert!(setup.library().join("songs/amazing-grace.opal").exists());

    let details = core.ask(GetItem { id: id.clone() }).await.unwrap();
    assert_eq!(details.item["title"], "Amazing Grace");
    assert_eq!(details.info.path, "songs/amazing-grace.opal");
    assert_eq!(details.issues, []);

    // Edit and save again.
    let mut item = details.item.clone();
    item["title"] = json!("Amazing Grace (My Chains Are Gone)");
    let receipt = core.dispatch(SaveItem { item }).await.unwrap();
    assert!(
        matches!(&receipt.events[0], Event::LibraryItemChanged { title, .. } if title.ends_with("Gone)"))
    );

    // Undo the edit, then the creation.
    let receipt = core.dispatch(Undo {}).await.unwrap();
    assert!(
        matches!(&receipt.events[0], Event::LibraryItemChanged { title, .. } if title == "Amazing Grace")
    );
    let receipt = core.dispatch(Undo {}).await.unwrap();
    assert_eq!(
        receipt.events[0],
        Event::LibraryItemRemoved {
            id: id.clone(),
            external: false
        }
    );
    assert!(!setup.library().join("songs/amazing-grace.opal").exists());
    assert_eq!(core.dispatch(Undo {}).await, Err(ApiError::NothingToUndo));

    // And redo both.
    core.dispatch(Redo {}).await.unwrap();
    core.dispatch(Redo {}).await.unwrap();
    let details = core.ask(GetItem { id }).await.unwrap();
    assert_eq!(details.item["title"], "Amazing Grace (My Chains Are Gone)");
}

#[tokio::test]
async fn live_and_library_changes_share_one_history() {
    let setup = Setup::new("history").await;
    let core = &setup.core;
    core.dispatch(LoadSlides {
        slides: vec!["one".into()],
    })
    .await
    .unwrap();
    let receipt = core
        .dispatch(SaveItem { item: song("Song") })
        .await
        .unwrap();
    let id = added_id(&receipt.events);
    core.dispatch(LoadSlides {
        slides: vec!["two".into()],
    })
    .await
    .unwrap();

    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().slides, ["one"]);
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(
        core.ask(GetItem { id: id.clone() }).await,
        Err(ApiError::ItemNotFound { id })
    );
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(
        core.ask(GetLiveState {}).await.unwrap().slides,
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn undo_leaves_files_changed_outside_opal_alone() {
    let setup = Setup::new("outside").await;
    let core = &setup.core;
    core.dispatch(SaveItem { item: song("Mine") })
        .await
        .unwrap();
    let file = setup.library().join("songs/mine.opal");
    let theirs = std::fs::read_to_string(&file)
        .unwrap()
        .replace("Mine", "Theirs");
    std::fs::write(&file, &theirs).unwrap();

    assert_eq!(
        core.dispatch(Undo {}).await,
        Err(ApiError::ChangedOutside {
            path: "songs/mine.opal".into()
        })
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    // The step is kept, so undo fails the same way until it is dealt with.
    assert!(matches!(
        core.dispatch(Undo {}).await,
        Err(ApiError::ChangedOutside { .. })
    ));
}

#[tokio::test]
async fn delete_duplicate_and_assets() {
    let setup = Setup::new("ops").await;
    let core = &setup.core;
    let receipt = core
        .dispatch(SaveItem {
            item: song("Original"),
        })
        .await
        .unwrap();
    let id = added_id(&receipt.events);

    let receipt = core
        .dispatch(DuplicateItem {
            id: id.clone(),
            title: Some("Copy".into()),
        })
        .await
        .unwrap();
    let copy = added_id(&receipt.events);
    assert_ne!(copy, id);

    let receipt = core
        .dispatch(DeleteItem {
            id: id.clone(),
            others: Vec::new(),
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events[0],
        Event::LibraryItemRemoved {
            id: id.clone(),
            external: false
        }
    );
    assert!(matches!(
        core.dispatch(DeleteItem {
            id: id.clone(),
            others: Vec::new()
        })
        .await,
        Err(ApiError::ItemNotFound { .. })
    ));
    assert!(matches!(
        core.dispatch(DeleteItem {
            id: "not-an-id".into(),
            others: Vec::new(),
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    let picture = setup.dir.0.join("picture.png");
    std::fs::write(&picture, b"a picture").unwrap();
    let receipt = core
        .dispatch(AddAsset {
            path: picture.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    let Event::LibraryAssetAdded {
        asset,
        path,
        existing: false,
    } = &receipt.events[0]
    else {
        panic!("{receipt:?}");
    };
    assert!(asset.starts_with("blake3:"));
    assert!(setup.library().join(path).exists());

    let state = core.ask(GetLibraryState {}).await.unwrap();
    let library = state.library.unwrap();
    assert_eq!(library.name, "Church");
    assert_eq!(library.items, 1);
    assert_eq!(state.revision, receipt.revision);
}

#[tokio::test]
async fn bad_items_are_refused_with_where_the_problem_is() {
    let setup = Setup::new("bad").await;
    let core = &setup.core;
    let mut item = song("");
    item["title"] = json!("");
    assert!(matches!(
        core.dispatch(SaveItem { item }).await,
        Err(ApiError::InvalidItem { count: 1, path, .. }) if path == "/title"
    ));
    let mut item = song("Shape");
    item["content"]["sections"] = json!("not a list");
    assert!(matches!(
        core.dispatch(SaveItem { item }).await,
        Err(ApiError::InvalidItem { path, .. }) if path == "/content/sections"
    ));
    let mut item = song("Newer");
    item["version"] = json!(9);
    assert!(matches!(
        core.dispatch(SaveItem { item }).await,
        Err(ApiError::ItemReadOnly { .. })
    ));
}

#[tokio::test]
async fn opening_another_library_drops_undo_for_the_first() {
    let setup = Setup::new("switch").await;
    let core = &setup.core;
    core.dispatch(SaveItem {
        item: song("First"),
    })
    .await
    .unwrap();
    let other = setup.dir.0.join("Other");
    core.dispatch(CreateLibrary {
        path: other.to_string_lossy().into_owned(),
        name: "Other".into(),
    })
    .await
    .unwrap();
    assert_eq!(core.dispatch(Undo {}).await, Err(ApiError::NothingToUndo));

    // Reopening the first works, and its file is still there.
    let receipt = core
        .dispatch(OpenLibrary {
            path: setup.library().to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    assert!(matches!(
        &receipt.events[0],
        Event::LibraryOpened { items: 1, .. }
    ));
}

/// Waits for an event that `wanted` accepts, up to thirty seconds (file
/// system events can be slow on a busy machine).
async fn wait_for(
    events: &mut tokio::sync::broadcast::Receiver<opal_api::EventRecord>,
    wanted: impl Fn(&Event) -> bool,
) -> Event {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let record = events.recv().await.unwrap();
            if wanted(&record.event) {
                return record.event;
            }
        }
    })
    .await
    .expect("the event arrived")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_watcher_picks_up_changes_and_conflicts() {
    let setup = Setup::watching("watch").await;
    let core = &setup.core;
    let receipt = core
        .dispatch(SaveItem {
            item: song("Amazing Grace"),
        })
        .await
        .unwrap();
    let id = added_id(&receipt.events);
    let mut events = core.subscribe();
    // Give the watcher a moment to start on every platform.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;

    // Someone edits the file on another computer.
    let file = setup.library().join("songs/amazing-grace.opal");
    let theirs = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\"Amazing Grace\"", "\"Amazing Grace (edited)\"");
    std::fs::write(&file, &theirs).unwrap();
    let event = wait_for(&mut events, |e| {
        matches!(e, Event::LibraryItemChanged { .. })
    })
    .await;
    assert!(
        matches!(event, Event::LibraryItemChanged { title, external: true, .. } if title == "Amazing Grace (edited)")
    );

    // Then a sync client leaves a conflicted copy.
    let copy = "songs/amazing-grace (Pat's conflicted copy 2026-11-29).opal";
    std::fs::write(
        setup.library().join(copy),
        theirs.replace("(edited)", "(Pat)"),
    )
    .unwrap();
    let event = wait_for(&mut events, |e| {
        matches!(e, Event::LibraryConflictFound { .. })
    })
    .await;
    assert_eq!(
        event,
        Event::LibraryConflictFound {
            id: id.clone(),
            files: vec![copy.into(), "songs/amazing-grace.opal".into()],
        }
    );

    let list = core.ask(ListConflicts {}).await.unwrap();
    let conflict = &list.conflicts[0];
    assert_eq!(conflict.kind, ConflictKind::SyncConflict);
    assert_eq!(conflict.files[1].sync_client.as_deref(), Some("dropbox"));
    assert_eq!(
        conflict.files[1].item.as_ref().unwrap()["title"],
        "Amazing Grace (Pat)"
    );
    assert_eq!(conflict.suggested.action, ConflictAction::Keep);

    // Keep both as separate songs.
    let receipt = core
        .dispatch(ResolveConflict {
            id: id.clone(),
            action: ConflictAction::KeepSeparate,
            file: copy.into(),
            into: None,
            name: None,
        })
        .await
        .unwrap();
    assert!(
        receipt
            .events
            .contains(&Event::LibraryConflictResolved { id: id.clone() })
    );
    assert_eq!(core.ask(ListConflicts {}).await.unwrap().conflicts, []);

    // Opal's own write is not reported back as an external change.
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    while let Ok(record) = events.try_recv() {
        assert!(
            !matches!(
                record.event,
                Event::LibraryItemChanged { external: true, .. }
                    | Event::LibraryItemAdded { external: true, .. }
            ),
            "{record:?}"
        );
    }

    // Undo puts the conflict back.
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(core.ask(ListConflicts {}).await.unwrap().conflicts.len(), 1);
}

#[tokio::test]
async fn search_through_the_core() {
    let setup = Setup::new("search").await;
    let core = &setup.core;
    for title in [
        "Amazing Grace",
        "How Great Thou Art",
        "Great Is Thy Faithfulness",
    ] {
        core.dispatch(SaveItem { item: song(title) }).await.unwrap();
    }
    let results = core
        .ask(Search {
            query: "great".into(),
            sort: SearchSort::Title,
            ..Search::default()
        })
        .await
        .unwrap();
    let titles: Vec<&str> = results.hits.iter().map(|h| h.item.title.as_str()).collect();
    assert_eq!(titles, ["Great Is Thy Faithfulness", "How Great Thou Art"]);
    assert_eq!(results.total, 2);
    assert!(matches!(
        core.ask(Search {
            sort: SearchSort::Field,
            ..Search::default()
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    let receipt = core.dispatch(Reindex {}).await.unwrap();
    assert_eq!(receipt.events, [Event::LibraryReindexed { items: 3 }]);
}

#[tokio::test]
async fn favourites_are_marked_found_and_undone() {
    let setup = Setup::new("favourites").await;
    let core = &setup.core;
    let grace = added_id(
        &core
            .dispatch(SaveItem {
                item: song("Amazing Grace"),
            })
            .await
            .unwrap()
            .events,
    );
    core.dispatch(SaveItem {
        item: song("How Great Thou Art"),
    })
    .await
    .unwrap();
    let favourites = || async {
        core.ask(Search {
            favourites: true,
            ..Search::default()
        })
        .await
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| (hit.item.title, hit.item.favourite))
        .collect::<Vec<_>>()
    };
    assert_eq!(favourites().await, Vec::<(String, bool)>::new());
    core.dispatch(opal_api::SetFavourite {
        id: grace.clone(),
        favourite: true,
        others: Vec::new(),
    })
    .await
    .unwrap();
    assert_eq!(favourites().await, [("Amazing Grace".to_owned(), true)]);
    // Saved in the file.
    let details = core.ask(GetItem { id: grace.clone() }).await.unwrap();
    assert_eq!(details.item["favourite"], json!(true));
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(favourites().await, Vec::<(String, bool)>::new());
}

#[tokio::test]
async fn several_items_change_together_and_undo_as_one() {
    let setup = Setup::new("several").await;
    let core = &setup.core;
    let mut ids = Vec::new();
    for title in ["Amazing Grace", "How Great Thou Art", "Be Thou My Vision"] {
        let receipt = core.dispatch(SaveItem { item: song(title) }).await.unwrap();
        ids.push(added_id(&receipt.events));
    }
    let titles = |favourites: bool| async move {
        let mut titles: Vec<String> = core
            .ask(Search {
                favourites,
                ..Search::default()
            })
            .await
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| hit.item.title)
            .collect();
        titles.sort();
        titles
    };

    // Favourites: both at once, and one Undo takes both back.
    core.dispatch(opal_api::SetFavourite {
        id: ids[0].clone(),
        favourite: true,
        others: vec![ids[1].clone()],
    })
    .await
    .unwrap();
    assert_eq!(titles(true).await, ["Amazing Grace", "How Great Thou Art"]);
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(titles(true).await, Vec::<String>::new());

    // Tags: merged keeps each item's own, adds the new and takes away
    // those removed.
    core.dispatch(opal_api::SetTags {
        id: ids[0].clone(),
        tags: vec!["Easter".into(), "Hymn".into()],
        others: Vec::new(),
        merge: false,
        remove: Vec::new(),
    })
    .await
    .unwrap();
    core.dispatch(opal_api::SetTags {
        id: ids[0].clone(),
        tags: vec!["Christmas".into()],
        others: vec![ids[1].clone()],
        merge: true,
        remove: vec!["hymn".into()],
    })
    .await
    .unwrap();
    let tags =
        |id: String| async move { core.ask(GetItem { id }).await.unwrap().item["tags"].clone() };
    assert_eq!(tags(ids[0].clone()).await, json!(["Easter", "Christmas"]));
    assert_eq!(tags(ids[1].clone()).await, json!(["Christmas"]));

    // Delete: all three, then one Undo brings them all back.
    core.dispatch(DeleteItem {
        id: ids[0].clone(),
        others: vec![ids[1].clone(), ids[2].clone()],
    })
    .await
    .unwrap();
    assert_eq!(titles(false).await, Vec::<String>::new());
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(
        titles(false).await,
        ["Amazing Grace", "Be Thou My Vision", "How Great Thou Art"]
    );
}

#[tokio::test]
async fn packs_through_the_core() {
    let setup = Setup::new("packs").await;
    let core = &setup.core;
    let receipt = core
        .dispatch(SaveItem {
            item: song("Amazing Grace"),
        })
        .await
        .unwrap();
    let id = added_id(&receipt.events);
    let pack = setup.dir.0.join("grace.opal-pack");
    let path = pack.to_string_lossy().into_owned();
    let receipt = core
        .dispatch(ExportPack {
            items: vec![id.clone()],
            all: false,
            path: path.clone(),
        })
        .await
        .unwrap();
    assert!(matches!(
        &receipt.events[..],
        [Event::LibraryPackExported { items: 1, .. }]
    ));

    // The library already has it, unchanged.
    let contents = core.ask(InspectPack { path: path.clone() }).await.unwrap();
    assert_eq!(contents.items[0].clash, PackClash::SameId);
    assert_eq!(contents.items[0].default_item, Some(PackItemChoice::Skip));

    // Import a copy anyway, then undo it.
    let receipt = core
        .dispatch(ImportPack {
            path: path.clone(),
            items: [(id.clone(), PackItemChoice::Copy)].into(),
            styles: std::collections::BTreeMap::default(),
        })
        .await
        .unwrap();
    assert!(
        receipt
            .events
            .iter()
            .any(|e| matches!(e, Event::LibraryItemAdded { .. }))
    );
    assert!(
        receipt
            .events
            .iter()
            .any(|e| matches!(e, Event::LibraryPackImported { added: 1, .. }))
    );
    assert_eq!(
        core.ask(GetLibraryState {})
            .await
            .unwrap()
            .library
            .unwrap()
            .items,
        2
    );
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(
        core.ask(GetLibraryState {})
            .await
            .unwrap()
            .library
            .unwrap()
            .items,
        1
    );

    std::fs::write(&pack, b"not a pack").unwrap();
    assert!(matches!(
        core.ask(InspectPack { path }).await,
        Err(ApiError::InvalidPack { .. })
    ));
}

#[tokio::test]
async fn the_editor_opens_library_items() {
    let setup = Setup::new("editor").await;
    let core = &setup.core;
    let receipt = core
        .dispatch(SaveItem {
            item: song("Grace"),
        })
        .await
        .unwrap();
    let id = added_id(&receipt.events);

    // An id the library does not have is refused, changing nothing.
    assert_eq!(
        core.dispatch(OpenEditor {
            id: "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10".into(),
            entry: None,
        })
        .await,
        Err(ApiError::ItemNotFound {
            id: "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10".into()
        })
    );
    assert_eq!(core.ask(GetEditorState {}).await.unwrap().id, None);

    let receipt = core
        .dispatch(OpenEditor {
            id: id.clone(),
            entry: None,
        })
        .await
        .unwrap();
    assert!(receipt.events.contains(&Event::EditorChanged {
        id: Some(id.clone()),
        entry: None,
    }));
    let state = core.ask(GetEditorState {}).await.unwrap();
    assert_eq!(state.id.as_deref(), Some(id.as_str()));
    assert_eq!(state.revision, receipt.revision);
    // The interface opens its editor window; the panels stay as they are.
    assert_eq!(
        receipt.events,
        [Event::EditorChanged {
            id: Some(id.clone()),
            entry: None,
        }]
    );

    // Opening it again changes nothing.
    let again = core
        .dispatch(OpenEditor {
            id: id.clone(),
            entry: None,
        })
        .await
        .unwrap();
    assert!(!again.changed());

    let closed = core.dispatch(CloseEditor {}).await.unwrap();
    assert_eq!(
        closed.events,
        vec![Event::EditorChanged {
            id: None,
            entry: None,
        }]
    );

    // Opening another library closes the editor.
    core.dispatch(OpenEditor { id, entry: None }).await.unwrap();
    let other = setup.dir.0.join("Other");
    let mut events = core.subscribe();
    core.dispatch(CreateLibrary {
        path: other.to_string_lossy().into_owned(),
        name: "Other".into(),
    })
    .await
    .unwrap();
    assert_eq!(core.ask(GetEditorState {}).await.unwrap().id, None);
    let mut closed = false;
    while let Ok(record) = events.try_recv() {
        closed |= record.event
            == Event::EditorChanged {
                id: None,
                entry: None,
            };
    }
    assert!(closed);
}

/// The example theme items, as JSON for `library.save_item`.
fn theme(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schemas/examples")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[tokio::test]
async fn the_default_theme_is_saved_and_reaches_live_items() {
    use opal_api::{LoadItem, SetBibleTheme, SetDefaultTheme};

    let setup = Setup::new("default-theme").await;
    let core = &setup.core;
    let light = theme("opal-light.opal");
    let light_id = light["id"].as_str().unwrap().to_owned();
    core.dispatch(SaveItem { item: light }).await.unwrap();

    // Only themes can be the default.
    let song_id = core
        .dispatch(SaveItem {
            item: song("Amazing Grace"),
        })
        .await
        .unwrap()
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    assert!(matches!(
        core.dispatch(SetDefaultTheme {
            theme: Some(song_id.clone()),
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    let receipt = core
        .dispatch(SetDefaultTheme {
            theme: Some(light_id.clone()),
        })
        .await
        .unwrap();
    assert!(receipt.events.iter().any(|event| matches!(
        event,
        Event::LibraryThemesChanged { default: Some(id), bible: None } if *id == light_id
    )));
    core.dispatch(SetBibleTheme { theme: None }).await.unwrap();
    let info = core.ask(GetLibraryState {}).await.unwrap().library.unwrap();
    assert_eq!(info.default_theme.as_deref(), Some(light_id.as_str()));
    assert_eq!(info.bible_theme, None);

    // The editor asks which theme a song uses, and why.
    let theme = core
        .ask(opal_api::GetItemTheme {
            id: song_id.clone(),
            unsaved: false,
            theme: None,
        })
        .await
        .unwrap();
    assert_eq!(theme.theme.as_deref(), Some(light_id.as_str()));
    assert_eq!(theme.source, "default");
    assert_eq!(theme.title.as_deref(), Some("Opal Light"));
    assert!(theme.item.is_some());

    // A theme chosen in the editor and not saved yet is the item's own.
    let unsaved = core
        .ask(opal_api::GetItemTheme {
            id: song_id.clone(),
            unsaved: true,
            theme: Some(light_id.clone()),
        })
        .await
        .unwrap();
    assert_eq!(unsaved.theme.as_deref(), Some(light_id.as_str()));
    assert_eq!(unsaved.source, "item");

    // A song loaded live comes with the library's default theme.
    let item = core.ask(GetItem { id: song_id }).await.unwrap();
    let path = setup.library().join(&item.info.path);
    core.dispatch(LoadItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    let live = core.live_item().borrow().clone().unwrap();
    let theme = live.theme.as_ref().unwrap();
    assert_eq!(theme.item.id.to_string(), light_id);
    assert_eq!(theme.root.as_deref(), Some(setup.library().as_path()));
}

#[tokio::test]
async fn the_ccli_licence_is_a_setting_on_this_computer() {
    use opal_api::{GetSettings, SetCcliLicence};

    let dir = TempDir::new("settings");
    let file = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    assert_eq!(core.ask(GetSettings {}).await.unwrap().ccli_licence, None);
    let receipt = core
        .dispatch(SetCcliLicence {
            licence: Some(" 1234567 ".into()),
        })
        .await
        .unwrap();
    assert!(receipt.events.iter().any(|event| matches!(
        event,
        Event::CcliLicenceChanged { licence: Some(l) } if l == "1234567"
    )));
    assert_eq!(
        core.ask(GetSettings {})
            .await
            .unwrap()
            .ccli_licence
            .as_deref(),
        Some("1234567")
    );
    // Setting the same number again changes nothing.
    let again = core
        .dispatch(SetCcliLicence {
            licence: Some("1234567".into()),
        })
        .await
        .unwrap();
    assert_eq!(again.events.len(), 0);

    // It is kept for next time.
    let later = CoreBuilder::new().settings_file(&file).spawn();
    assert_eq!(
        later
            .ask(GetSettings {})
            .await
            .unwrap()
            .ccli_licence
            .as_deref(),
        Some("1234567")
    );
    // Empty clears it.
    later
        .dispatch(SetCcliLicence {
            licence: Some("  ".into()),
        })
        .await
        .unwrap();
    assert_eq!(later.ask(GetSettings {}).await.unwrap().ccli_licence, None);
}

#[tokio::test]
async fn starter_themes_are_added_once_and_evening_becomes_the_default() {
    use opal_api::AddStarterThemes;

    let setup = Setup::new("starters").await;
    let core = &setup.core;
    let receipt = core.dispatch(AddStarterThemes {}).await.unwrap();
    let added = receipt
        .events
        .iter()
        .filter(|event| matches!(event, Event::LibraryItemAdded { kind, .. } if kind == "theme"))
        .count();
    assert_eq!(added, opal_model::theme::starters().len());
    let evening = opal_model::theme::default_starter().id.to_string();
    let info = core.ask(GetLibraryState {}).await.unwrap().library.unwrap();
    assert_eq!(info.default_theme.as_deref(), Some(evening.as_str()));

    // Again: nothing new, and the default is left alone.
    let again = core.dispatch(AddStarterThemes {}).await.unwrap();
    assert!(
        again
            .events
            .iter()
            .all(|event| !matches!(event, Event::LibraryItemAdded { .. })),
        "{:?}",
        again.events
    );
}

#[tokio::test]
async fn starter_styles_are_added_once() {
    let setup = Setup::new("starter-styles").await;
    let core = &setup.core;
    let added = |receipt: opal_api::Receipt| {
        receipt
            .events
            .iter()
            .filter(
                |event| matches!(event, Event::LibraryItemAdded { kind, .. } if kind == "style"),
            )
            .count()
    };
    let first = core.dispatch(opal_api::AddStarterStyles {}).await.unwrap();
    assert_eq!(added(first), opal_model::style::starters::starters().len());
    let again = core.dispatch(opal_api::AddStarterStyles {}).await.unwrap();
    assert_eq!(added(again), 0);
}

#[tokio::test]
async fn a_library_keeps_a_bible_theme() {
    let setup = Setup::new("bible-theme").await;
    let core = &setup.core;
    core.dispatch(opal_api::AddStarterThemes {}).await.unwrap();
    let plain_bible = opal_model::theme::bible_starter().id.to_string();
    let info = core.ask(GetLibraryState {}).await.unwrap().library.unwrap();
    assert_eq!(info.bible_theme.as_deref(), Some(plain_bible.as_str()));

    // The other Bible themes go; the last one stays.
    let starters = opal_model::theme::starters();
    let others: Vec<String> = starters
        .iter()
        .filter(|item| item.title.ends_with(" Bible") && item.id.to_string() != plain_bible)
        .map(|item| item.id.to_string())
        .collect();
    core.dispatch(DeleteItem {
        id: others[0].clone(),
        others: others[1..].to_vec(),
    })
    .await
    .unwrap();
    let mut item = core
        .ask(GetItem {
            id: plain_bible.clone(),
        })
        .await
        .unwrap()
        .item;
    item["content"]["for"] = json!("songs");
    assert!(matches!(
        core.dispatch(SaveItem { item }).await,
        Err(ApiError::LastBibleTheme { .. })
    ));
}

#[tokio::test]
async fn themes_change_a_property_at_a_time_and_undo() {
    use opal_api::{ChangeTheme, ChangeThemeLayer, SetThemeBackground, ThemeBackground};

    let setup = Setup::new("theme-edits").await;
    let core = &setup.core;
    core.dispatch(opal_api::AddStarterThemes {}).await.unwrap();
    let evening = opal_model::theme::default_starter().id.to_string();
    let content = || async {
        core.ask(GetItem {
            id: evening.clone(),
        })
        .await
        .unwrap()
        .item["content"]
            .clone()
    };
    let lyrics = |content: &Value| {
        content["masters"][0]["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["id"] == "lyrics")
            .unwrap()
            .clone()
    };

    // A layer: the outline is added and the frame kept.
    core.dispatch(ChangeThemeLayer {
        id: evening.clone(),
        layer: "lyrics".into(),
        changes: json!({"format": {"outline": {"width": 0.04, "color": "#102030"}}}),
    })
    .await
    .unwrap();
    let after = content().await;
    assert_eq!(lyrics(&after)["format"]["outline"]["width"], json!(0.04));
    assert!(lyrics(&after)["frame"].is_object());

    // The theme itself.
    core.dispatch(ChangeTheme {
        id: evening.clone(),
        changes: json!({"format": {"caps": "all"}}),
    })
    .await
    .unwrap();
    assert_eq!(content().await["format"]["caps"], json!("all"));

    // The background: a colour removes Evening's glow.
    core.dispatch(SetThemeBackground {
        id: evening.clone(),
        kind: ThemeBackground::Colour,
        colour: Some("#223344".into()),
        ..SetThemeBackground::default()
    })
    .await
    .unwrap();
    let after = content().await;
    assert_eq!(after["background"], json!("background"));
    assert_eq!(after["palette"]["background"], json!("#223344"));
    assert!(after.get("layers").is_none());

    // A picture the library doesn't have is refused.
    let refused = core
        .dispatch(SetThemeBackground {
            id: evening.clone(),
            kind: ThemeBackground::Picture,
            asset: Some(format!("blake3:{}", "ab".repeat(32))),
            ..SetThemeBackground::default()
        })
        .await;
    assert!(matches!(refused, Err(ApiError::InvalidArguments { .. })));
    // So is a video part that ends before it starts.
    let refused = core
        .dispatch(SetThemeBackground {
            id: evening.clone(),
            kind: ThemeBackground::Colour,
            start: Some(8.0),
            end: Some(2.0),
            ..SetThemeBackground::default()
        })
        .await;
    assert!(matches!(refused, Err(ApiError::InvalidArguments { .. })));
    // So is a change the format doesn't allow.
    let refused = core
        .dispatch(ChangeThemeLayer {
            id: evening.clone(),
            layer: "lyrics".into(),
            changes: json!({"format": {"weight": 5000}}),
        })
        .await;
    assert!(refused.is_err(), "{refused:?}");

    // Each change undoes on its own, newest first.
    core.dispatch(Undo {}).await.unwrap();
    assert!(content().await["layers"].is_array());
    core.dispatch(Undo {}).await.unwrap();
    assert!(content().await["format"].get("caps").is_none());
    core.dispatch(Undo {}).await.unwrap();
    assert!(lyrics(&content().await)["format"].get("outline").is_none());
    core.dispatch(Redo {}).await.unwrap();
    assert_eq!(
        lyrics(&content().await)["format"]["outline"]["color"],
        json!("#102030")
    );
}

#[tokio::test]
async fn a_bible_theme_is_saved_loaded_and_changed_keeping_unknown_fields() {
    use opal_api::ChangeTheme;

    let setup = Setup::new("bible-theme").await;
    let core = &setup.core;
    let mut item = theme("opal-light.opal");
    item["content"]["for"] = json!("bible");
    item["content"]["laterSetting"] = json!({"keep": [1, 2]});
    item["laterField"] = json!("kept");
    let receipt = core.dispatch(SaveItem { item }).await.unwrap();
    let id = added_id(&receipt.events);
    let file = std::fs::read_dir(setup.library().join("themes"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| std::fs::read_to_string(path).unwrap().contains(id.as_str()))
        .unwrap();
    let on_disk = || -> Value { serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap() };
    let loaded = || async { core.ask(GetItem { id: id.clone() }).await.unwrap().item };

    // Written to the file and read back, with what Opal doesn't know.
    for written in [on_disk(), loaded().await] {
        assert_eq!(written["content"]["for"], json!("bible"));
        assert_eq!(written["content"]["laterSetting"], json!({"keep": [1, 2]}));
        assert_eq!(written["laterField"], json!("kept"));
    }

    // Back to All: the field goes, as for a theme that never had it.
    core.dispatch(ChangeTheme {
        id: id.clone(),
        changes: json!({"for": null}),
    })
    .await
    .unwrap();
    let after = on_disk();
    assert!(after["content"].get("for").is_none());
    assert_eq!(after["content"]["laterSetting"], json!({"keep": [1, 2]}));
    assert_eq!(after["laterField"], json!("kept"));
    // Bible again, then undone.
    core.dispatch(ChangeTheme {
        id: id.clone(),
        changes: json!({"for": "bible"}),
    })
    .await
    .unwrap();
    assert_eq!(loaded().await["content"]["for"], json!("bible"));
    core.dispatch(Undo {}).await.unwrap();
    assert!(loaded().await["content"].get("for").is_none());
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(loaded().await["content"]["for"], json!("bible"));
    // Anything else is still refused.
    assert!(
        core.dispatch(ChangeTheme {
            id,
            changes: json!({"laterSetting": 1}),
        })
        .await
        .is_err()
    );
}

#[tokio::test]
async fn outputs_keep_their_own_theme_and_safe_area() {
    use opal_api::{GetSettings, OutputId, SetOutputSafeArea, SetOutputTheme};

    let setup = Setup::new("output-look").await;
    let core = &setup.core;
    let dark = theme("opal-dark.opal");
    let dark_id = dark["id"].as_str().unwrap().to_owned();
    core.dispatch(SaveItem { item: dark }).await.unwrap();

    // Insets are checked.
    assert!(matches!(
        core.dispatch(SetOutputSafeArea {
            output: None,
            top: 0.5,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    let receipt = core
        .dispatch(SetOutputSafeArea {
            output: None,
            top: 0.05,
            right: 0.04,
            bottom: 0.05,
            left: 0.04,
        })
        .await
        .unwrap();
    assert!(
        receipt
            .events
            .iter()
            .any(|event| matches!(event, Event::OutputSettingsChanged { .. }))
    );

    // Only themes can be an output's theme.
    assert!(
        core.dispatch(SetOutputTheme {
            output: None,
            theme: Some("0193b6c2-6d1e-7c55-9a0e-000000000000".into()),
        })
        .await
        .is_err()
    );
    core.dispatch(SetOutputTheme {
        output: None,
        theme: Some(dark_id.clone()),
    })
    .await
    .unwrap();
    let settings = core.ask(GetSettings {}).await.unwrap();
    let main = &settings.outputs[&OutputId::main()];
    assert_eq!(main.theme.as_deref(), Some(dark_id.as_str()));
    assert!((main.safe_area.top - 0.05).abs() < 1e-9);

    // Clearing both forgets the output.
    core.dispatch(SetOutputTheme {
        output: None,
        theme: None,
    })
    .await
    .unwrap();
    core.dispatch(SetOutputSafeArea {
        output: None,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    })
    .await
    .unwrap();
    assert!(core.ask(GetSettings {}).await.unwrap().outputs.is_empty());
}

#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one story, start to finish")]
async fn a_service_is_built_edited_saved_reopened_and_shown() {
    use opal_api::{
        AddServiceHeading, AddToService, GetServiceState, GoToEntry, MoveInService, NewService,
        OpenService, RemoveFromService, SetServiceEntry,
    };

    let setup = Setup::new("service").await;
    let core = &setup.core;
    let added = |receipt: opal_api::Receipt| {
        receipt
            .events
            .iter()
            .find_map(|event| match event {
                Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                _ => None,
            })
            .unwrap()
    };
    let grace = added(
        core.dispatch(SaveItem {
            item: song("Amazing Grace"),
        })
        .await
        .unwrap(),
    );
    let vision = added(
        core.dispatch(SaveItem {
            item: song("Be Thou My Vision"),
        })
        .await
        .unwrap(),
    );

    // Nothing to add to yet.
    assert_eq!(
        core.dispatch(AddServiceHeading {
            title: "Sermon".into(),
            at: None
        })
        .await,
        Err(ApiError::NoService)
    );

    core.dispatch(NewService {
        title: Some("Sunday morning".into()),
        date: Some("2026-12-06".into()),
    })
    .await
    .unwrap();
    core.dispatch(AddToService {
        item: grace.clone(),
        variation: None,
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();
    core.dispatch(AddServiceHeading {
        title: "Sermon".into(),
        at: None,
    })
    .await
    .unwrap();
    core.dispatch(AddToService {
        item: vision.clone(),
        variation: None,
        at: Some(0),
        others: Vec::new(),
    })
    .await
    .unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    let titles: Vec<&str> = state.entries.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["Be Thou My Vision", "Amazing Grace", "Sermon"]);
    assert!(!state.saved);
    let grace_entry = state.entries[1].id.clone();

    core.dispatch(SetServiceEntry {
        entry: grace_entry.clone(),
        notes: Some("Key change at the end".into()),
        length: Some(240.0),
        variation: None,
        title: None,
        advance: Some(8.0),
        looped: Some(true),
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
    })
    .await
    .unwrap();
    core.dispatch(MoveInService {
        entry: grace_entry.clone(),
        to: 0,
        others: Vec::new(),
    })
    .await
    .unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert_eq!(state.entries[0].id, grace_entry);
    assert_eq!(
        state.entries[0].notes.as_deref(),
        Some("Key change at the end")
    );
    assert!((state.entries[1].planned_start - 240.0).abs() < 1e-9);
    assert!((state.planned_length - 240.0).abs() < 1e-9);

    // Undo puts it back where it was; redo moves it again.
    core.dispatch(Undo {}).await.unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert_eq!(state.entries[1].id, grace_entry);
    core.dispatch(Redo {}).await.unwrap();

    // Saved as a file, then opened again.
    let file = std::env::temp_dir().join(format!(
        "opal-core-library-{}-Sunday morning.opal-service",
        std::process::id()
    ));
    let path = file.to_string_lossy().into_owned();
    core.dispatch(opal_api::SaveServiceAs {
        path: path.clone(),
        without_media: false,
    })
    .await
    .unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert!(state.saved, "saving marks the service saved");
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(OpenService { path }).await.unwrap();
    let _ = std::fs::remove_file(&file);
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert!(
        state.title.ends_with("Sunday morning"),
        "named after its file: {}",
        state.title
    );
    assert_eq!(state.entries.len(), 3);
    assert!(state.saved);

    // Headings show nothing; items go live.
    let heading = state.entries[2].id.clone();
    assert!(matches!(
        core.dispatch(GoToEntry { entry: heading }).await,
        Err(ApiError::InvalidArguments { .. })
    ));
    core.dispatch(GoToEntry {
        entry: grace_entry.clone(),
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.item.unwrap().title, "Amazing Grace");
    // The entry moves on by itself every 8 seconds, looping.
    assert_eq!(
        live.advance,
        Some(opal_api::AutoAdvance {
            seconds: 8.0,
            looped: true
        })
    );
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert_eq!(state.live_entry.as_deref(), Some(grace_entry.as_str()));

    core.dispatch(RemoveFromService {
        entry: grace_entry,
        others: Vec::new(),
    })
    .await
    .unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert_eq!(state.entries.len(), 2);
    assert!(!state.saved);
}

#[tokio::test]
async fn an_unsaved_service_is_kept_safe_and_recovered() {
    use opal_api::{AddServiceHeading, GetServiceState, NewService};

    let setup = Setup::new("autosave").await;
    let autosave = TempDir::new("autosave-folder");
    let kept = autosave.0.join("service.opal");
    let cache = TempDir::new("autosave-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .autosave_dir(&autosave.0)
        .spawn();
    core.dispatch(OpenLibrary {
        path: setup.library().to_string_lossy().into_owned(),
    })
    .await
    .unwrap();
    core.dispatch(NewService {
        title: Some("Evening".into()),
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(AddServiceHeading {
        title: "Welcome".into(),
        at: None,
    })
    .await
    .unwrap();
    // Written a moment after the change.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !kept.exists() && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(kept.exists(), "the unsaved service is kept");

    // Opal stops unexpectedly; next time the service is back.
    drop(core);
    let again = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .autosave_dir(&autosave.0)
        .spawn();
    again
        .dispatch(OpenLibrary {
            path: setup.library().to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    let state = again
        .ask(GetServiceState {})
        .await
        .unwrap()
        .service
        .unwrap();
    assert_eq!(state.title, "Evening");
    assert_eq!(state.entries.len(), 1);
    assert!(state.recovered && !state.saved);

    // Saving it removes the kept copy.
    again
        .dispatch(opal_api::SaveServiceAs {
            path: autosave
                .0
                .join("Evening.opal-service")
                .to_string_lossy()
                .into_owned(),
            without_media: false,
        })
        .await
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while kept.exists() && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(!kept.exists(), "a saved service is not kept");
    let state = again
        .ask(GetServiceState {})
        .await
        .unwrap()
        .service
        .unwrap();
    assert!(!state.recovered && state.saved);
}

#[tokio::test]
async fn songs_come_from_pasted_text_and_files() {
    use opal_api::{AddSongFromText, ImportFiles};

    let setup = Setup::new("import").await;
    let core = &setup.core;
    let receipt = core
        .dispatch(AddSongFromText {
            text: "Verse 1\nAmazing [G]grace, how sweet the sound\nThat saved a wretch like me\n\nChorus\nMy chains are gone\n".into(),
            title: Some("Amazing Grace (My Chains Are Gone)".into()),
        })
        .await
        .unwrap();
    let id = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, kind, .. } if kind == "song" => Some(id.clone()),
            _ => None,
        })
        .expect("a song was added");
    let details = core.ask(GetItem { id }).await.unwrap();
    assert_eq!(details.info.title, "Amazing Grace (My Chains Are Gone)");
    assert_eq!(
        details.item["content"]["sections"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Nothing to make a song from.
    assert!(matches!(
        core.dispatch(AddSongFromText {
            text: "  \n\n".into(),
            title: None,
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    // A ChordPro file.
    let file = setup.dir.0.join("song.cho");
    std::fs::write(&file, "{title: Be Thou My Vision}\n[D]Be Thou my vision\n").unwrap();
    let receipt = core
        .dispatch(ImportFiles {
            path: file.to_string_lossy().into_owned(),
            format: None,
        })
        .await
        .unwrap();
    assert!(receipt.events.iter().any(|event| matches!(
        event,
        Event::LibraryItemAdded { title, .. } if title == "Be Thou My Vision"
    )));
}

/// A small OpenLP data folder: a theme, custom slides, a Bible and a
/// service using them.
fn openlp_data_folder(data: &std::path::Path) {
    use std::io::Write as _;
    std::fs::create_dir_all(data.join("themes/Blue")).unwrap();
    std::fs::write(
        data.join("themes/Blue/Blue.json"),
        r##"{"background": {"type": "solid", "color": "#102040"}, "font": {"main": {"name": "Inter", "size": 40, "color": "#FFFFFF"}}, "theme_name": "Blue"}"##,
    )
    .unwrap();
    std::fs::create_dir_all(data.join("custom")).unwrap();
    rusqlite::Connection::open(data.join("custom/custom.sqlite"))
        .unwrap()
        .execute_batch(
            "CREATE TABLE custom_slide (id INTEGER PRIMARY KEY, title TEXT, text TEXT, credits TEXT, theme_name TEXT);
             INSERT INTO custom_slide VALUES (1, 'Welcome', '<song version=\"1.0\"><lyrics><verse type=\"custom\" label=\"1\">Welcome, everyone</verse></lyrics></song>', '', '');",
        )
        .unwrap();
    std::fs::create_dir_all(data.join("bibles")).unwrap();
    rusqlite::Connection::open(data.join("bibles/Test Bible (TB).sqlite"))
        .unwrap()
        .execute_batch(
            "CREATE TABLE metadata (key TEXT PRIMARY KEY, value TEXT);
             CREATE TABLE book (id INTEGER PRIMARY KEY, book_reference_id INTEGER, testament_reference_id INTEGER, name TEXT);
             CREATE TABLE verse (id INTEGER PRIMARY KEY, book_id INTEGER, chapter INTEGER, verse INTEGER, text TEXT);
             INSERT INTO metadata VALUES ('name', 'Test Bible (TB)');
             INSERT INTO book VALUES (1, 43, 2, 'John');
             INSERT INTO verse VALUES (1, 1, 3, 16, 'For God so loved the world');",
        )
        .unwrap();
    std::fs::create_dir_all(data.join("servicemanager")).unwrap();
    let mut zip = zip::ZipWriter::new(
        std::fs::File::create(data.join("servicemanager/Sunday 2026-12-06.osz")).unwrap(),
    );
    zip.start_file("service_data.osj", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(
        br#"[{"openlp_core": {"service-theme": "Blue"}},
            {"serviceitem": {"header": {"plugin": "custom", "title": "Welcome"}, "data": []}},
            {"serviceitem": {"header": {"plugin": "bibles", "title": "John 3:16 TB"}, "data": []}},
            {"serviceitem": {"header": {"plugin": "alerts", "title": "Car alert"}, "data": []}}]"#,
    )
    .unwrap();
    zip.finish().unwrap();
}

#[tokio::test]
async fn an_openlp_data_folder_comes_across_whole() {
    use opal_api::{ImportFiles, ListBibles};

    let setup = Setup::new("openlp-data").await;
    let core = &setup.core;
    let data = setup.dir.0.join("OpenLP/Data");
    openlp_data_folder(&data);
    // Services come across as files, in the folder chosen for them.
    let services = setup.dir.0.join("Services");
    core.dispatch(opal_api::SetDefaults {
        service_folder: Some(services.to_string_lossy().into_owned()),
        ..Default::default()
    })
    .await
    .unwrap();
    let import = || {
        core.dispatch(ImportFiles {
            path: data.to_string_lossy().into_owned(),
            format: None,
        })
    };
    let receipt = import().await.unwrap();
    let Some(Event::LibraryImported {
        added,
        skipped,
        not_imported,
        ..
    }) = receipt.events.last()
    else {
        panic!("the summary comes last: {:?}", receipt.events);
    };
    for kind in ["theme", "slides", "service", "bible"] {
        assert_eq!(added.get(kind), Some(&1), "{kind}: {added:?}");
    }
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].reason.fluent_id, "import-skip-unsupported-entry");
    assert!(not_imported.is_empty());
    assert!(
        receipt
            .events
            .iter()
            .any(|e| matches!(e, Event::BibleAdded { id, .. } if id == "tb"))
    );
    let bibles = core.ask(ListBibles {}).await.unwrap();
    assert_eq!(bibles.bibles.len(), 1);
    assert_eq!(bibles.bibles[0].name, "Test Bible");

    // Again: the library's copy of the Bible is used, not a second one.
    let receipt = import().await.unwrap();
    assert!(
        !receipt
            .events
            .iter()
            .any(|e| matches!(e, Event::BibleAdded { .. }))
    );
    assert_eq!(core.ask(ListBibles {}).await.unwrap().bibles.len(), 1);
    // A second file beside the first, never over it.
    let mut files: Vec<String> = std::fs::read_dir(&services)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            "Sunday 2026-12-06 2.opal-service",
            "Sunday 2026-12-06.opal-service"
        ]
    );
    let service = service_in(&services.join(&files[0]));
    let entries = &service["content"]["entries"];
    assert_eq!(entries[1]["passage"]["bible"], "tb");
    assert_eq!(entries[1]["passage"]["reference"], "John 3:16");
}

/// OpenLP shows custom slides with the theme chosen for them: imported,
/// they use the theme that came across under that name, or one the
/// library already has; slides without one, or with a theme that isn't
/// there, keep the library's default.
#[tokio::test]
async fn openlp_custom_slides_keep_their_theme() {
    use opal_api::{GetItem, ImportFiles};

    let setup = Setup::new("openlp-slide-themes").await;
    let core = &setup.core;
    let data = setup.dir.0.join("OpenLP/Data");
    std::fs::create_dir_all(data.join("themes/Blue")).unwrap();
    std::fs::write(
        data.join("themes/Blue/Blue.json"),
        r##"{"background": {"type": "solid", "color": "#102040"}, "font": {"main": {"name": "Inter", "size": 40, "color": "#FFFFFF"}}, "theme_name": "Blue"}"##,
    )
    .unwrap();
    std::fs::create_dir_all(data.join("custom")).unwrap();
    rusqlite::Connection::open(data.join("custom/custom.sqlite"))
        .unwrap()
        .execute_batch(
            "CREATE TABLE custom_slide (id INTEGER PRIMARY KEY, title TEXT, text TEXT, credits TEXT, theme_name TEXT);
             INSERT INTO custom_slide VALUES (1, 'Welcome', '<song version=\"1.0\"><lyrics><verse type=\"custom\" label=\"1\">Welcome</verse></lyrics></song>', '', 'Blue');
             INSERT INTO custom_slide VALUES (2, 'Notices', '<song version=\"1.0\"><lyrics><verse type=\"custom\" label=\"1\">Notices</verse></lyrics></song>', '', '');
             INSERT INTO custom_slide VALUES (3, 'Prayer', '<song version=\"1.0\"><lyrics><verse type=\"custom\" label=\"1\">Prayer</verse></lyrics></song>', '', 'Gone');",
        )
        .unwrap();
    let receipt = core
        .dispatch(ImportFiles {
            path: data.to_string_lossy().into_owned(),
            format: None,
        })
        .await
        .unwrap();
    let added = |kind: &str, wanted: &str| {
        receipt
            .events
            .iter()
            .find_map(|event| match event {
                Event::LibraryItemAdded {
                    id, kind: k, title, ..
                } if k == kind && title == wanted => Some(id.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{wanted} was imported"))
    };
    let blue = added("theme", "Blue");
    let theme_of = |id: String| async move {
        let details = core.ask(GetItem { id }).await.unwrap();
        details.item["theme"]["ref"].as_str().map(str::to_owned)
    };
    assert_eq!(
        theme_of(added("slides", "Welcome")).await,
        Some(blue.clone())
    );
    assert_eq!(theme_of(added("slides", "Notices")).await, None);
    assert_eq!(theme_of(added("slides", "Prayer")).await, None);

    // Imported again without the theme, the slides find the library's.
    std::fs::remove_dir_all(data.join("themes")).unwrap();
    let receipt = core
        .dispatch(ImportFiles {
            path: data.to_string_lossy().into_owned(),
            format: None,
        })
        .await
        .unwrap();
    let again = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, title, .. } if title == "Welcome" => Some(id.clone()),
            _ => None,
        })
        .expect("Welcome came across again");
    assert_eq!(theme_of(again).await, Some(blue));
}

#[tokio::test]
async fn pasted_words_find_the_song_the_library_has() {
    use opal_api::{AddSongFromText, MatchSongs, MatchedOn};

    let setup = Setup::new("match").await;
    let core = &setup.core;
    core.dispatch(AddSongFromText {
        text: "Verse 1\nA lantern on the [G]hill is burning bright\nIt calls the weary travellers home tonight\n".into(),
        title: Some("Lantern on the Hill".into()),
    })
    .await
    .unwrap();
    let found = core
        .ask(MatchSongs {
            text: Some("it calls the weary travellers home tonight".into()),
            title: Some("The Lantern".into()),
            ..MatchSongs::default()
        })
        .await
        .unwrap();
    assert_eq!(found.matches.len(), 1);
    assert_eq!(found.matches[0].item.title, "Lantern on the Hill");
    assert_eq!(found.matches[0].matched[0], MatchedOn::Words);
    assert!(matches!(
        core.ask(MatchSongs::default()).await,
        Err(ApiError::InvalidArguments { .. })
    ));
}

#[tokio::test]
async fn the_list_of_bibles_says_which_mark_paragraphs() {
    use opal_api::{ImportBible, ListBibles};

    let setup = Setup::new("bible-paragraphs").await;
    let core = &setup.core;
    for (name, first) in [
        ("plain", "First words."),
        ("marked", r#"<BR art="x-p"/>First words."#),
    ] {
        let path = setup.dir.0.join(format!("{name}.xml"));
        std::fs::write(
            &path,
            format!(
                r#"<XMLBIBLE biblename="{name}"><INFORMATION><title>{name}</title><identifier>{name}</identifier></INFORMATION>
                  <BIBLEBOOK bnumber="43"><CHAPTER cnumber="3"><VERS vnumber="16">{first}</VERS></CHAPTER></BIBLEBOOK>
                </XMLBIBLE>"#
            ),
        )
        .unwrap();
        core.dispatch(ImportBible {
            paths: vec![path.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .await
        .unwrap();
    }
    let bibles = core.ask(ListBibles {}).await.unwrap().bibles;
    let paragraphs: Vec<(&str, bool)> = bibles
        .iter()
        .map(|b| (b.name.as_str(), b.paragraphs))
        .collect();
    assert_eq!(paragraphs, [("marked", true), ("plain", false)]);
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one story, from importing to a service"
)]
async fn bibles_are_imported_and_passages_shown() {
    use opal_api::{GetPassage, ImportBible, ListBibles, SetBibleTheme, ShowPassage};

    let setup = Setup::new("bibles").await;
    let core = &setup.core;
    let zefania = setup.dir.0.join("sample.xml");
    std::fs::write(
        &zefania,
        r#"<XMLBIBLE biblename="Sample">
          <INFORMATION><title>Sample Bible</title><identifier>SMP</identifier><rights>Public domain</rights></INFORMATION>
          <BIBLEBOOK bnumber="43"><CHAPTER cnumber="3">
            <VERS vnumber="16">First words.</VERS><VERS vnumber="17">Second words.</VERS>
            <VERS vnumber="18">Third words.</VERS>
          </CHAPTER></BIBLEBOOK>
        </XMLBIBLE>"#,
    )
    .unwrap();
    let receipt = core
        .dispatch(ImportBible {
            paths: vec![zefania.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(matches!(
        receipt.events.as_slice(),
        [Event::BibleAdded { id, .. }] if id == "smp"
    ));
    assert!(setup.library().join("bibles/smp.opal-bible").exists());
    let bibles = core.ask(ListBibles {}).await.unwrap().bibles;
    assert_eq!(bibles.len(), 1);
    assert_eq!(bibles[0].abbreviation, "SMP");

    let passage = core
        .ask(GetPassage {
            bible: "smp".into(),
            reference: "Jn 3:16-17".into(),
        })
        .await
        .unwrap();
    assert_eq!(passage.reference, "John 3:16–17");
    let words: Vec<&str> = passage.verses.iter().map(|v| v.text.as_str()).collect();
    assert_eq!(words, ["First words.", "Second words."]);

    // The library's Bible theme is used for passages.
    let evening = added_id(
        &core
            .dispatch(SaveItem {
                item: theme("opal-dark.opal"),
            })
            .await
            .unwrap()
            .events,
    );
    core.dispatch(SetBibleTheme {
        theme: Some(evening),
    })
    .await
    .unwrap();
    core.dispatch(ShowPassage {
        bible: "smp".into(),
        reference: "John 3:16-18".into(),
        verse_layout: Some(opal_api::VerseLayout::VersePerSlide),
        second_bible: None,
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(
        live.slides,
        ["16 First words.", "17 Second words.", "18 Third words."]
    );
    assert_eq!(live.item.unwrap().title, "John 3:16–18 (SMP)");
    let shown = core.live_item().borrow().clone().unwrap();
    assert_eq!(
        shown.theme.as_ref().map(|d| d.source),
        Some(opal_model::theme::ThemeSource::DefaultBible)
    );

    assert!(matches!(
        core.dispatch(ShowPassage {
            bible: "smp".into(),
            reference: "Rom 1:1".into(),
            verse_layout: None,
            second_bible: None,
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    assert!(matches!(
        core.ask(GetPassage {
            bible: "nothing".into(),
            reference: "John 3:16".into(),
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    // A passage in a service, shown from there.
    core.dispatch(opal_api::NewService {
        title: Some("Morning".into()),
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(opal_api::AddPassageToService {
        bible: "smp".into(),
        reference: "jn 3:17-18".into(),
        verse_layout: Some(opal_api::VerseLayout::VersePerSlide),
        at: None,
        second_bible: None,
    })
    .await
    .unwrap();
    assert!(matches!(
        core.dispatch(opal_api::AddPassageToService {
            bible: "smp".into(),
            reference: "Rom 1".into(),
            verse_layout: None,
            at: None,
            second_bible: None,
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    let service = core
        .ask(opal_api::GetServiceState {})
        .await
        .unwrap()
        .service
        .unwrap();
    assert_eq!(service.entries.len(), 1);
    let entry = &service.entries[0];
    assert_eq!(entry.kind, "passage");
    assert_eq!(entry.title, "John 3:17–18 (SMP)");
    assert_eq!(
        entry.passage.as_ref().map(|p| p.reference.as_str()),
        Some("jn 3:17-18")
    );
    core.dispatch(opal_api::GoToEntry {
        entry: entry.id.clone(),
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides, ["17 Second words.", "18 Third words."]);

    // Without verse numbers, by this computer's default.
    let receipt = core
        .dispatch(opal_api::SetDefaults {
            verse_numbers: Some(false),
            verse_layout: None,
            verse_brackets: None,
            new_chapters_only: None,
            reference_separators: None,
            book_names: None,
            slides_advance: None,
            countdown_seconds: None,
            song_capitals: None,
            song_cover: None,
            song_footer: None,
            bible_footer: None,
            bible_reference: None,
            update_service_on_edit: None,
            service_name: None,
            service_day: None,
            service_time: None,
            service_folder: None,
            item_transition: None,
            item_transition_seconds: None,
            item_transition_direction: None,
        })
        .await
        .unwrap();
    assert!(matches!(
        receipt.events.as_slice(),
        [Event::DefaultsChanged { defaults }] if !defaults.verse_numbers
    ));
    core.dispatch(opal_api::GoToEntry {
        entry: entry.id.clone(),
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides, ["Second words.", "Third words."]);
}

#[tokio::test]
async fn defaults_apply_to_new_service_entries_and_are_checked() {
    let setup = Setup::new("defaults").await;
    let core = &setup.core;
    let defaults = |advance: Option<f64>| opal_api::SetDefaults {
        verse_numbers: None,
        verse_layout: None,
        verse_brackets: None,
        new_chapters_only: None,
        reference_separators: None,
        book_names: None,
        slides_advance: advance,
        countdown_seconds: None,
        song_capitals: None,
        song_cover: None,
        song_footer: None,
        bible_footer: None,
        bible_reference: None,
        update_service_on_edit: None,
        service_name: None,
        service_day: None,
        service_time: None,
        service_folder: None,
        item_transition: None,
        item_transition_seconds: None,
        item_transition_direction: None,
    };
    // Out of range.
    for bad in [-1.0, f64::NAN, 4000.0] {
        assert!(matches!(
            core.dispatch(defaults(Some(bad))).await,
            Err(ApiError::InvalidArguments { .. })
        ));
    }
    core.dispatch(defaults(Some(8.0))).await.unwrap();
    assert_eq!(
        core.ask(opal_api::GetSettings {})
            .await
            .unwrap()
            .defaults
            .slides_advance,
        Some(8.0)
    );

    let slides = added_id(
        &core
            .dispatch(SaveItem {
                item: serde_json::json!({
                    "kind": "slides",
                    "title": "Notices",
                    "content": {"sections": [{"id": "s1", "type": "other", "slides": [["One"], ["Two"]]}]},
                }),
            })
            .await
            .unwrap()
            .events,
    );
    core.dispatch(opal_api::NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(opal_api::AddToService {
        item: slides,
        variation: None,
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();
    let service = core
        .ask(opal_api::GetServiceState {})
        .await
        .unwrap()
        .service
        .unwrap();
    assert_eq!(
        service.entries[0].advance,
        Some(opal_api::AutoAdvance {
            seconds: 8.0,
            looped: true
        })
    );

    // Turned off again.
    core.dispatch(defaults(Some(0.0))).await.unwrap();
    assert_eq!(
        core.ask(opal_api::GetSettings {})
            .await
            .unwrap()
            .defaults
            .slides_advance,
        None
    );
}

#[tokio::test]
async fn the_last_library_and_service_are_remembered() {
    use opal_api::{GetSettings, NewService, SetReopen};

    let dir = TempDir::new("reopen");
    let cache = TempDir::new("reopen-cache");
    let settings = dir.0.join("settings.json");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .settings_file(&settings)
        .spawn();
    let root = dir.0.join("Library");
    core.dispatch(CreateLibrary {
        path: root.to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let remembered = core.ask(GetSettings {}).await.unwrap();
    assert!(!remembered.start_empty);
    let library = remembered.last_library.expect("the library is remembered");
    assert!(std::path::Path::new(&library).ends_with("Library"));
    assert_eq!(remembered.last_service, None);

    // A new service is remembered once it is saved.
    core.dispatch(NewService {
        title: Some("Morning".into()),
        date: None,
    })
    .await
    .unwrap();
    assert_eq!(core.ask(GetSettings {}).await.unwrap().last_service, None);
    let id = dir
        .0
        .join("Morning.opal-service")
        .to_string_lossy()
        .into_owned();
    core.dispatch(opal_api::SaveServiceAs {
        path: id.clone(),
        without_media: false,
    })
    .await
    .unwrap();
    assert_eq!(
        core.ask(GetSettings {}).await.unwrap().last_service,
        Some(id.clone())
    );

    let receipt = core.dispatch(SetReopen { reopen: false }).await.unwrap();
    assert_eq!(receipt.events, [Event::ReopenChanged { reopen: false }]);

    // Kept for the next start.
    drop(core);
    let again = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .settings_file(&settings)
        .spawn();
    let kept = again.ask(GetSettings {}).await.unwrap();
    assert!(kept.start_empty);
    assert_eq!(kept.last_service, Some(id));
}

#[tokio::test]
async fn service_entries_know_their_kind_and_slides() {
    use opal_api::{AddServiceHeading, AddToService, GetEntrySlides, GetServiceState, NewService};

    let setup = Setup::new("entry-slides").await;
    let core = &setup.core;
    let grace = added_id(
        &core
            .dispatch(SaveItem {
                item: song("Amazing Grace"),
            })
            .await
            .unwrap()
            .events,
    );
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(AddToService {
        item: grace,
        variation: None,
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();
    core.dispatch(AddServiceHeading {
        title: "Sermon".into(),
        at: None,
    })
    .await
    .unwrap();
    let service = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert_eq!(service.entries[0].item_kind.as_deref(), Some("song"));
    assert_eq!(service.entries[1].item_kind, None);

    let slides = core
        .ask(GetEntrySlides {
            entry: service.entries[0].id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(slides.slides, ["Amazing grace"]);
    assert_eq!(slides.sections[0].key, "V1");
    // Headings show nothing; the live slides are untouched.
    assert!(matches!(
        core.ask(GetEntrySlides {
            entry: service.entries[1].id.clone(),
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    assert_eq!(
        core.ask(GetLiveState {}).await.unwrap().slides,
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn an_import_that_cant_start_says_why() {
    let setup = Setup::new("import-error").await;
    let import = |path: &std::path::Path| {
        setup.core.dispatch(opal_api::ImportFiles {
            path: path.to_string_lossy().into_owned(),
            format: None,
        })
    };
    let notes = setup.dir.0.join("notes.xyz");
    std::fs::write(&notes, b"hello").unwrap();
    let result = import(&notes).await;
    assert!(
        matches!(&result, Err(ApiError::NotImported { reason, .. }) if reason == "unknown_format"),
        "{result:?}"
    );
    let damaged = setup.dir.0.join("Damaged.opal");
    std::fs::write(&damaged, b"{ not json").unwrap();
    let result = import(&damaged).await;
    assert!(
        matches!(&result, Err(ApiError::NotImported { reason, path, .. })
            if reason == "unreadable" && path.ends_with("Damaged.opal")),
        "{result:?}"
    );
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one story, from adding files to a picture going live"
)]
async fn media_files_become_items_of_their_type() {
    use opal_api::{AddMedia, Search};

    let setup = Setup::new("media").await;
    let core = &setup.core;
    // A 3 × 2 PNG's header is enough to read its size.
    let picture = setup.dir.0.join("sunrise_loop.png");
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&3u32.to_be_bytes());
    png.extend_from_slice(&2u32.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(&picture, &png).unwrap();
    let video = setup.dir.0.join("Countdown.mov");
    std::fs::write(&video, b"not really a video").unwrap();
    let notes = setup.dir.0.join("notes.pdf");
    std::fs::write(&notes, b"%PDF").unwrap();

    let paths = |files: &[&std::path::Path]| {
        files
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    let receipt = core
        .dispatch(AddMedia {
            paths: paths(&[&picture, &video, &notes]),
        })
        .await
        .unwrap();
    let added = receipt
        .events
        .iter()
        .filter(|e| matches!(e, Event::LibraryItemAdded { kind, .. } if kind == "media"))
        .count();
    assert_eq!(added, 2);
    // Nothing Opal knows: refused, naming the file.
    assert_eq!(
        core.dispatch(AddMedia {
            paths: paths(&[&notes])
        })
        .await,
        Err(ApiError::NotMedia {
            file: "notes.pdf".into(),
            others: 0,
        })
    );
    let deck = setup.dir.0.join("Notices.pptx");
    assert_eq!(
        core.dispatch(AddMedia {
            paths: paths(&[&deck, &notes])
        })
        .await,
        Err(ApiError::NotMedia {
            file: "Notices.pptx".into(),
            others: 1,
        })
    );

    let search = |types: &[&str]| Search {
        query: String::new(),
        kinds: vec!["media".into(), "camera".into()],
        types: types.iter().map(|t| (*t).to_owned()).collect(),
        fields: Vec::new(),
        favourites: false,
        tags: Vec::new(),
        folder: None,
        subfolders: false,
        sort: opal_api::SearchSort::Title,
        sort_field: None,
        descending: false,
        limit: None,
        offset: 0,
    };
    let images = core.ask(search(&["image"])).await.unwrap();
    assert_eq!(images.hits.len(), 1);
    let hit = &images.hits[0];
    assert_eq!(hit.item.title, "sunrise loop");
    assert_eq!(hit.item_type, "image");
    assert_eq!(hit.columns.get("size").map(String::as_str), Some("3 × 2"));
    assert_eq!(
        hit.columns.get("file_name").map(String::as_str),
        Some("sunrise_loop.png")
    );
    let videos = core.ask(search(&["video"])).await.unwrap();
    assert_eq!(videos.hits.len(), 1);
    assert_eq!(videos.hits[0].item.errors, 0);

    // A picture goes live on its own: one slide, drawn with the picture.
    core.dispatch(opal_api::LoadItem {
        path: setup
            .library()
            .join(&hit.item.path)
            .to_string_lossy()
            .into_owned(),
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides, [""]);
    let shown = core.live_item().borrow().clone().unwrap();
    let theme = shown.theme.as_ref().expect("the picture's theme");
    let opal_model::Body::Theme { content, .. } = &theme.item.body else {
        panic!("a picture is shown with a theme");
    };
    // The theme's picture is in its assets, so outputs can load it.
    assert_eq!(theme.item.assets.len(), 1);
    assert_eq!(
        content.layers[0].props.asset.as_ref(),
        Some(&theme.item.assets[0].asset())
    );
    assert_eq!(theme.source, opal_model::theme::ThemeSource::Item);
    // A video goes live as one slide drawn with nothing, so the outputs'
    // playing video shows.
    let video = &videos.hits[0];
    core.dispatch(opal_api::LoadItem {
        path: setup
            .library()
            .join(&video.item.path)
            .to_string_lossy()
            .into_owned(),
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    let shown = core.live_item().borrow().clone().unwrap();
    let theme = shown.theme.as_ref().expect("the video's theme");
    let opal_model::Body::Theme { content, .. } = &theme.item.body else {
        panic!("a video is shown with a theme");
    };
    assert_eq!(content.layers.len(), 0);
    assert!(theme.root.is_some(), "outputs find the file in the library");
}

#[tokio::test]
async fn added_videos_get_their_size_and_length_from_the_probe() {
    use opal_core::ports::{MediaFacts, MediaProbe};

    struct Fake;
    impl MediaProbe for Fake {
        fn probe(&self, _path: &std::path::Path) -> MediaFacts {
            MediaFacts {
                width: Some(1920),
                height: Some(1080),
                duration: Some(32.5),
            }
        }
    }

    let dir = TempDir::new("probe");
    let cache = TempDir::new("probe-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .media_probe(std::sync::Arc::new(Fake))
        .spawn();
    core.dispatch(CreateLibrary {
        path: dir.0.join("Library").to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let video = dir.0.join("loop.mp4");
    std::fs::write(&video, b"stand-in").unwrap();
    core.dispatch(opal_api::AddMedia {
        paths: vec![video.to_string_lossy().into_owned()],
    })
    .await
    .unwrap();
    let found = core
        .ask(opal_api::Search {
            query: String::new(),
            kinds: vec!["media".into()],
            types: Vec::new(),
            fields: Vec::new(),
            favourites: false,
            tags: Vec::new(),
            folder: None,
            subfolders: false,
            sort: opal_api::SearchSort::Title,
            sort_field: None,
            descending: false,
            limit: None,
            offset: 0,
        })
        .await
        .unwrap();
    let columns = &found.hits[0].columns;
    assert_eq!(columns.get("duration").map(String::as_str), Some("32.5"));
    assert_eq!(columns.get("size").map(String::as_str), Some("1920 × 1080"));

    // In a service, it plans its own length.
    core.dispatch(opal_api::NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(opal_api::AddToService {
        item: found.hits[0].item.id.clone(),
        variation: None,
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();
    let service = core
        .ask(opal_api::GetServiceState {})
        .await
        .unwrap()
        .service
        .unwrap();
    assert_eq!(service.entries[0].length, Some(33.0));
}

#[tokio::test]
async fn the_sound_outputs_are_settings() {
    use opal_api::{SetSoundOutput, SoundRole};

    let dir = TempDir::new("sound");
    let settings = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&settings).spawn();
    let receipt = core
        .dispatch(SetSoundOutput {
            device: Some("  Hall speakers ".into()),
            role: SoundRole::Live,
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::SoundOutputChanged {
            device: Some("Hall speakers".into()),
            role: SoundRole::Live,
        }]
    );
    // Preview has its own, such as headphones at the desk.
    let receipt = core
        .dispatch(SetSoundOutput {
            device: Some("Headphones".into()),
            role: SoundRole::Preview,
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::SoundOutputChanged {
            device: Some("Headphones".into()),
            role: SoundRole::Preview,
        }]
    );
    let saved: opal_api::Settings =
        serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert_eq!(saved.sound_output.as_deref(), Some("Hall speakers"));
    assert_eq!(saved.preview_sound_output.as_deref(), Some("Headphones"));
    // Empty is the computer's default; the same again changes nothing.
    let receipt = core
        .dispatch(SetSoundOutput {
            device: Some(String::new()),
            role: SoundRole::Live,
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::SoundOutputChanged {
            device: None,
            role: SoundRole::Live,
        }]
    );
    let receipt = core
        .dispatch(SetSoundOutput {
            device: None,
            role: SoundRole::Live,
        })
        .await
        .unwrap();
    assert_eq!(receipt.events, []);
    // Without `role`, it is the live output.
    let args: SetSoundOutput =
        serde_json::from_value(serde_json::json!({"device": "Desk"})).unwrap();
    assert_eq!(args.role, SoundRole::Live);
}

/// A video added to the library in `setup`: its path in the library.
async fn add_video(setup: &Setup) -> String {
    let video = setup.dir.0.join("welcome.mp4");
    std::fs::write(&video, b"stand-in").unwrap();
    let receipt = setup
        .core
        .dispatch(opal_api::AddMedia {
            paths: vec![video.to_string_lossy().into_owned()],
        })
        .await
        .unwrap();
    let path = receipt
        .events
        .iter()
        .find_map(|e| match e {
            Event::LibraryItemAdded { path, .. } => Some(path.clone()),
            _ => None,
        })
        .unwrap();
    setup.library().join(&path).to_string_lossy().into_owned()
}

/// A media command with no seconds or volume.
fn media(action: opal_api::MediaAction) -> opal_api::ControlMedia {
    opal_api::ControlMedia {
        action,
        seconds: None,
        volume: None,
    }
}

#[tokio::test]
async fn a_live_video_can_be_paused_played_and_restarted() {
    use opal_api::{ControlMedia, MediaAction};

    let setup = Setup::new("transport").await;
    let core = &setup.core;
    // Nothing plays yet.
    assert!(matches!(
        core.dispatch(media(MediaAction::Pause)).await,
        Err(ApiError::InvalidArguments { .. })
    ));
    let path = add_video(&setup).await;
    let load = || opal_api::LoadItem {
        path: path.clone(),
        variation: None,
        languages: None,
    };
    core.dispatch(load()).await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert!(live.item.as_ref().unwrap().plays);
    assert!(!live.media_paused);
    // No outputs play it here, so how far it has got isn't known.
    assert_eq!(live.media, None);

    let receipt = core.dispatch(media(MediaAction::Pause)).await.unwrap();
    assert_eq!(
        receipt.events,
        [Event::MediaControlled {
            action: MediaAction::Pause,
            seconds: None,
            volume: None,
        }]
    );
    assert!(core.ask(GetLiveState {}).await.unwrap().media_paused);

    // Moving through it, or changing its volume, leaves it paused.
    let receipt = core
        .dispatch(ControlMedia {
            action: MediaAction::Seek,
            seconds: Some(12.5),
            volume: Some(0.3),
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::MediaControlled {
            action: MediaAction::Seek,
            seconds: Some(12.5),
            volume: None,
        }]
    );
    core.dispatch(ControlMedia {
        action: MediaAction::Volume,
        seconds: None,
        volume: Some(0.5),
    })
    .await
    .unwrap();
    assert!(core.ask(GetLiveState {}).await.unwrap().media_paused);
    for wrong in [
        media(MediaAction::Seek),
        media(MediaAction::Volume),
        ControlMedia {
            action: MediaAction::Seek,
            seconds: Some(-1.0),
            volume: None,
        },
        ControlMedia {
            action: MediaAction::Volume,
            seconds: None,
            volume: Some(1.5),
        },
    ] {
        assert!(
            matches!(
                core.dispatch(wrong.clone()).await,
                Err(ApiError::InvalidArguments { .. })
            ),
            "{wrong:?}"
        );
    }

    core.dispatch(media(MediaAction::Restart)).await.unwrap();
    assert!(!core.ask(GetLiveState {}).await.unwrap().media_paused);

    // Paused, then loaded again: it plays from the start.
    core.dispatch(media(MediaAction::Pause)).await.unwrap();
    core.dispatch(load()).await.unwrap();
    assert!(!core.ask(GetLiveState {}).await.unwrap().media_paused);
}

#[tokio::test]
async fn a_video_in_preview_has_its_own_controls() {
    use opal_api::{MediaAction, PreviewControlMedia};

    let setup = Setup::new("preview media").await;
    let core = &setup.core;
    let control = |action, seconds| PreviewControlMedia {
        action,
        seconds,
        volume: None,
    };
    // Nothing is in Preview.
    assert!(matches!(
        core.dispatch(control(MediaAction::Pause, None)).await,
        Err(ApiError::InvalidArguments { .. })
    ));
    let path = add_video(&setup).await;
    core.dispatch(opal_api::PreviewItem {
        path,
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    let preview = core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert!(preview.item.as_ref().unwrap().plays);
    assert_eq!(preview.media, None);
    let receipt = core
        .dispatch(control(MediaAction::Seek, Some(4.0)))
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::PreviewMediaControlled {
            action: MediaAction::Seek,
            seconds: Some(4.0),
            volume: None,
        }]
    );
    assert!(matches!(
        core.dispatch(control(MediaAction::Seek, None)).await,
        Err(ApiError::InvalidArguments { .. })
    ));
    // It's not the live item: Live's controls don't reach it.
    assert!(matches!(
        core.dispatch(media(MediaAction::Pause)).await,
        Err(ApiError::InvalidArguments { .. })
    ));
}

#[tokio::test]
async fn songs_have_tracks_to_play_live() {
    use opal_api::{AddTrack, MediaAction, PlayTrack};

    let setup = Setup::new("tracks").await;
    let core = &setup.core;
    let song = added_id(
        &core
            .dispatch(SaveItem {
                item: song("Amazing Grace"),
            })
            .await
            .unwrap()
            .events,
    );
    let sound = setup.dir.0.join("backing.mp3");
    std::fs::write(&sound, b"stand-in").unwrap();
    // Only sound files, and only for songs.
    let picture = setup.dir.0.join("cover.png");
    std::fs::write(&picture, b"stand-in").unwrap();
    assert!(matches!(
        core.dispatch(AddTrack {
            item: song.clone(),
            path: picture.to_string_lossy().into_owned(),
            name: None,
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    core.dispatch(AddTrack {
        item: song.clone(),
        path: sound.to_string_lossy().into_owned(),
        name: Some(" Backing track ".into()),
    })
    .await
    .unwrap();
    let details = core
        .ask(opal_api::GetItem { id: song.clone() })
        .await
        .unwrap();
    assert_eq!(details.item["core"]["tracks"][0]["name"], "Backing track");
    assert_eq!(details.issues.len(), 0, "{:?}", details.issues);

    // Live, the song offers its track; nothing plays until asked.
    let path = setup
        .library()
        .join(&details.info.path)
        .to_string_lossy()
        .into_owned();
    let load = || opal_api::LoadItem {
        path: path.clone(),
        variation: None,
        languages: None,
    };
    core.dispatch(load()).await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.item.as_ref().unwrap().tracks, ["Backing track"]);
    assert_eq!(live.track, None);
    assert!(matches!(
        core.dispatch(PlayTrack { track: Some(1) }).await,
        Err(ApiError::InvalidArguments { .. })
    ));
    let receipt = core.dispatch(PlayTrack { track: Some(0) }).await.unwrap();
    assert_eq!(receipt.events, [Event::TrackChanged { track: Some(0) }]);
    core.dispatch(media(MediaAction::Pause)).await.unwrap();
    assert!(core.ask(GetLiveState {}).await.unwrap().media_paused);

    // Another item going live stops it.
    let receipt = core.dispatch(load()).await.unwrap();
    assert!(
        receipt
            .events
            .contains(&Event::TrackChanged { track: None })
    );
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().track, None);
}

#[tokio::test]
async fn section_colours_are_set_checked_and_put_back() {
    use opal_api::{GetSettings, SetSectionColours};

    let setup = Setup::new("section-colours").await;
    let core = &setup.core;
    let set = |section_type: Option<&str>, colour: Option<&str>| SetSectionColours {
        section_type: section_type.map(Into::into),
        colour: colour.map(Into::into),
    };
    for bad in [
        set(Some("refrain"), Some("#123456")),
        set(Some("chorus"), Some("red")),
        set(Some("chorus"), Some("#12345")),
    ] {
        assert!(matches!(
            core.dispatch(bad).await,
            Err(ApiError::InvalidArguments { .. })
        ));
    }
    let receipt = core
        .dispatch(set(Some(" Chorus "), Some("AA3344")))
        .await
        .unwrap();
    let chorus = std::collections::BTreeMap::from([("chorus".to_owned(), "#aa3344".to_owned())]);
    assert_eq!(
        receipt.events,
        [Event::SectionColoursChanged {
            colours: chorus.clone()
        }]
    );
    assert_eq!(
        core.ask(GetSettings {}).await.unwrap().section_colours,
        chorus
    );
    // The same again changes nothing.
    let again = core
        .dispatch(set(Some("chorus"), Some("#aa3344")))
        .await
        .unwrap();
    assert_eq!(again.events, Vec::<Event>::new());

    // Every type at once, then every type back to Opal's own.
    core.dispatch(set(None, Some("#101010"))).await.unwrap();
    assert_eq!(
        core.ask(GetSettings {})
            .await
            .unwrap()
            .section_colours
            .len(),
        opal_model::SectionType::KNOWN.len()
    );
    core.dispatch(set(None, None)).await.unwrap();
    assert!(
        core.ask(GetSettings {})
            .await
            .unwrap()
            .section_colours
            .is_empty()
    );
}

#[tokio::test]
async fn live_feeds_are_added_and_go_live() {
    use opal_api::AddLiveFeed;

    let setup = Setup::new("feeds").await;
    let core = &setup.core;
    let feed = |title: &str, camera: Option<&str>, url: Option<&str>| AddLiveFeed {
        title: title.into(),
        camera: camera.map(Into::into),
        url: url.map(Into::into),
        ndi: None,
    };
    let ndi = |title: &str, source: &str, camera: Option<&str>| AddLiveFeed {
        ndi: Some(source.into()),
        ..feed(title, camera, None)
    };
    for bad in [
        feed("Both", Some("Stage camera"), Some("srt://10.0.0.5:9000")),
        ndi("Two", "STUDIO-PC (Camera 1)", Some("Stage camera")),
        ndi("Blank", " ", None),
        feed("Neither", None, None),
        feed("Odd", None, Some("file:///etc/passwd")),
        feed(" ", Some("Stage camera"), None),
    ] {
        assert!(matches!(
            core.dispatch(bad).await,
            Err(ApiError::InvalidArguments { .. })
        ));
    }
    let receipt = core
        .dispatch(feed("Stage camera", Some(" Stage camera "), None))
        .await
        .unwrap();
    let path = receipt
        .events
        .iter()
        .find_map(|e| match e {
            Event::LibraryItemAdded { path, kind, .. } if kind == "camera" => Some(path.clone()),
            _ => None,
        })
        .expect("a live feed item");
    core.dispatch(feed("Overflow stream", None, Some("srt://10.0.0.5:9000")))
        .await
        .unwrap();
    let receipt = core
        .dispatch(ndi("Studio", " STUDIO-PC (Camera 1) ", None))
        .await
        .unwrap();
    let ndi_path = receipt
        .events
        .iter()
        .find_map(|e| match e {
            Event::LibraryItemAdded { path, kind, .. } if kind == "camera" => Some(path.clone()),
            _ => None,
        })
        .expect("an NDI live feed item");
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(setup.library().join(&ndi_path)).unwrap()).unwrap();
    assert_eq!(
        saved["content"],
        serde_json::json!({ "ndi": "STUDIO-PC (Camera 1)" })
    );

    core.dispatch(opal_api::LoadItem {
        path: setup.library().join(&path).to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides, [""]);
    let shown = core.live_item().borrow().clone().unwrap();
    let theme = shown.theme.as_ref().expect("the feed's theme");
    let opal_model::Body::Theme { content, .. } = &theme.item.body else {
        panic!("a feed is shown with a theme");
    };
    assert_eq!(content.layers.len(), 0);
    let opal_model::Body::Camera { content, .. } = &shown.item.body else {
        panic!("the live item is the feed");
    };
    assert_eq!(content.device.as_deref(), Some("Stage camera"));
}

#[tokio::test]
async fn an_output_can_cover_part_of_its_screen() {
    use opal_api::{OutputRegion, SetOutputRegion};

    let dir = TempDir::new("region");
    let settings = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&settings).spawn();
    let region = |x, y, width, height| {
        Some(OutputRegion {
            x,
            y,
            width,
            height,
        })
    };
    // Outside the screen, too small, or not numbers.
    for bad in [
        region(0.5, 0.0, 0.6, 1.0),
        region(0.0, 0.0, 0.01, 1.0),
        region(f64::NAN, 0.0, 0.5, 0.5),
    ] {
        assert!(matches!(
            core.dispatch(SetOutputRegion {
                output: None,
                region: bad,
            })
            .await,
            Err(ApiError::InvalidArguments { .. })
        ));
    }
    // The top half of the screen: an LED wall's strip.
    let receipt = core
        .dispatch(SetOutputRegion {
            output: None,
            region: region(0.0, 0.0, 1.0, 0.5),
        })
        .await
        .unwrap();
    assert!(matches!(
        receipt.events.as_slice(),
        [Event::OutputSettingsChanged { settings, .. }] if settings.region == region(0.0, 0.0, 1.0, 0.5)
    ));
    let saved: opal_api::Settings =
        serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert_eq!(
        saved.outputs[&opal_api::OutputId::main()].region,
        region(0.0, 0.0, 1.0, 0.5)
    );
    // The whole screen again.
    core.dispatch(SetOutputRegion {
        output: None,
        region: None,
    })
    .await
    .unwrap();
    let saved: opal_api::Settings =
        serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert!(
        saved
            .outputs
            .get(&opal_api::OutputId::main())
            .is_none_or(|o| o.region.is_none())
    );
}

#[tokio::test]
async fn outputs_can_be_a_fill_and_key_pair() {
    use opal_api::{Keying, OutputId, SetOutputKeying};

    let dir = TempDir::new("keying");
    let settings = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&settings).spawn();
    let fill = OutputId::main();
    let key = OutputId("key".into());
    core.dispatch(SetOutputKeying {
        output: None,
        keying: Some(Keying::Fill),
    })
    .await
    .unwrap();
    let receipt = core
        .dispatch(SetOutputKeying {
            output: Some(key.clone()),
            keying: Some(Keying::Key),
        })
        .await
        .unwrap();
    assert!(matches!(
        receipt.events.as_slice(),
        [Event::OutputSettingsChanged { output, settings }]
            if *output == key && settings.keying == Some(Keying::Key)
    ));
    let saved: opal_api::Settings =
        serde_json::from_slice(&std::fs::read(&settings).unwrap()).unwrap();
    assert_eq!(saved.outputs[&fill].keying, Some(Keying::Fill));
    assert_eq!(saved.outputs[&key].keying, Some(Keying::Key));
}

#[tokio::test]
async fn presentations_and_web_pages_are_added() {
    use opal_api::{AddPresentation, AddWebPage};

    let setup = Setup::with_shows("presentations", std::sync::Arc::default()).await;
    let core = &setup.core;
    let sermon = setup.dir.0.join("Sunday_sermon.key");
    std::fs::write(&sermon, b"stand-in").unwrap();
    let handout = setup.dir.0.join("handout.pdf");
    std::fs::write(&handout, b"%PDF-1.7 stand-in").unwrap();
    let video = setup.dir.0.join("clip.mp4");
    std::fs::write(&video, b"stand-in").unwrap();
    let paths = |files: &[&std::path::Path]| {
        files
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    let receipt = core
        .dispatch(AddPresentation {
            paths: paths(&[&sermon, &handout, &video]),
        })
        .await
        .unwrap();
    let added = receipt
        .events
        .iter()
        .filter(|e| matches!(e, Event::LibraryItemAdded { kind, .. } if kind == "presentation"))
        .count();
    assert_eq!(added, 2);

    for (title, url) in [
        (" ", "https://example.org"),
        ("Notices", "file:///etc/passwd"),
    ] {
        assert!(matches!(
            core.dispatch(AddWebPage {
                title: title.into(),
                url: url.into(),
            })
            .await,
            Err(ApiError::InvalidArguments { .. })
        ));
    }
    core.dispatch(AddWebPage {
        title: "Notices".into(),
        url: " https://example.org/notices ".into(),
    })
    .await
    .unwrap();

    let found = core
        .ask(opal_api::Search {
            query: String::new(),
            kinds: vec!["presentation".into(), "web".into()],
            types: Vec::new(),
            fields: Vec::new(),
            favourites: false,
            tags: Vec::new(),
            folder: None,
            subfolders: false,
            sort: opal_api::SearchSort::Title,
            sort_field: None,
            descending: false,
            limit: None,
            offset: 0,
        })
        .await
        .unwrap();
    let types: Vec<(&str, &str)> = found
        .hits
        .iter()
        .map(|hit| (hit.item.title.as_str(), hit.item_type.as_str()))
        .collect();
    assert_eq!(
        types,
        [
            ("handout", "pdf"),
            ("Notices", "web"),
            ("Sunday sermon", "keynote")
        ]
    );
    assert!(found.hits.iter().all(|hit| hit.item.errors == 0));
}

/// A pretend presentation app: a show of four slides that records what it
/// was asked. `place` is where its show is; `None` until it opens.
#[derive(Default)]
struct FakeShows {
    log: std::sync::Mutex<Vec<String>>,
    place: std::sync::Mutex<Option<opal_core::ports::ShowPlace>>,
}

impl FakeShows {
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    fn moved_to(&self, slide: u32) {
        if let Some(place) = self.place.lock().unwrap().as_mut() {
            place.slide = slide;
        }
    }
}

impl opal_core::ports::ShowPort for FakeShows {
    fn open(
        &self,
        path: PathBuf,
        kind: opal_model::presentation::PresentationType,
        _options: opal_core::ports::ShowOptions,
    ) -> opal_core::ports::BoxFuture<'_, Result<opal_core::ports::OpenedShow, ApiError>> {
        Box::pin(async move {
            let name = path.extension().unwrap().to_string_lossy().into_owned();
            self.log
                .lock()
                .unwrap()
                .push(format!("open {kind} .{name}"));
            let place = opal_core::ports::ShowPlace { slide: 1, count: 4 };
            *self.place.lock().unwrap() = Some(place);
            Ok(opal_core::ports::OpenedShow {
                app: "Keynote".into(),
                place,
                animated: Vec::new(),
                notes: Vec::new(),
                notes_marks: Vec::new(),
            })
        })
    }

    fn step(
        &self,
        step: opal_core::ports::ShowStep,
    ) -> opal_core::ports::BoxFuture<'_, Result<opal_core::ports::ShowPlace, ApiError>> {
        use opal_core::ports::ShowStep;
        Box::pin(async move {
            self.log.lock().unwrap().push(format!("{step:?}"));
            let mut place = self.place.lock().unwrap();
            let place = place.as_mut().ok_or(ApiError::NoSlides)?;
            place.slide = match step {
                ShowStep::Next => (place.slide + 1).min(place.count),
                ShowStep::Previous => place.slide.saturating_sub(1).max(1),
                ShowStep::Slide(slide) => slide,
            };
            Ok(*place)
        })
    }

    fn place(&self) -> opal_core::ports::BoxFuture<'_, Option<opal_core::ports::ShowPlace>> {
        Box::pin(async { *self.place.lock().unwrap() })
    }

    fn pictures(
        &self,
        _path: PathBuf,
        kind: opal_model::presentation::PresentationType,
        _options: opal_core::ports::ShowOptions,
        _progress: opal_core::ports::Progress,
    ) -> opal_core::ports::BoxFuture<'_, Result<opal_core::ports::SlidePictures, ApiError>> {
        Box::pin(async move {
            self.log.lock().unwrap().push(format!("pictures {kind}"));
            // Real files, so they can be kept with the item.
            let root = std::env::temp_dir()
                .join(format!("opal-core-fake-pictures-{}", std::process::id()));
            let mut pages = Vec::new();
            for page in 0..3 {
                let png = format!("page {page}");
                let hash = blake3::hash(png.as_bytes()).to_hex().to_string();
                let folder = root.join("assets").join(&hash[..2]);
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::write(folder.join(format!("{hash}.png")), &png).unwrap();
                pages.push(hash);
            }
            Ok(opal_core::ports::SlidePictures {
                root,
                pages,
                ..opal_core::ports::SlidePictures::default()
            })
        })
    }

    fn stop(&self) -> opal_core::ports::BoxFuture<'_, ()> {
        Box::pin(async {
            if self.place.lock().unwrap().take().is_some() {
                self.log.lock().unwrap().push("stop".into());
            }
        })
    }
}

/// Waits up to five seconds for `done`.
async fn eventually(mut done: impl AsyncFnMut() -> bool) -> bool {
    for _ in 0..50 {
        if done().await {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    false
}

#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one story, start to end")]
async fn presentations_show_in_their_own_app() {
    use opal_api::{AddPresentation, GoToSlide, LoadItem, NextSlide, SetAdvance};

    let dir = TempDir::new("shows");
    let cache = TempDir::new("shows-cache");
    let shows = std::sync::Arc::new(FakeShows::default());
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .show_port(shows.clone())
        .spawn();
    let library = dir.0.join("Library");
    core.dispatch(CreateLibrary {
        path: library.to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let sermon = dir.0.join("sermon.key");
    std::fs::write(&sermon, b"stand-in").unwrap();
    let handout = dir.0.join("handout.pdf");
    std::fs::write(&handout, b"%PDF-1.7 stand-in").unwrap();
    core.dispatch(AddPresentation {
        paths: vec![
            sermon.to_string_lossy().into_owned(),
            handout.to_string_lossy().into_owned(),
        ],
    })
    .await
    .unwrap();
    let found = core
        .ask(Search {
            query: String::new(),
            kinds: vec!["presentation".into()],
            types: Vec::new(),
            fields: Vec::new(),
            favourites: false,
            tags: Vec::new(),
            folder: None,
            subfolders: false,
            sort: SearchSort::Title,
            sort_field: None,
            descending: false,
            limit: None,
            offset: 0,
        })
        .await
        .unwrap();
    let path = |title: &str| {
        let hit = found
            .hits
            .iter()
            .find(|hit| hit.item.title == title)
            .unwrap();
        library.join(&hit.item.path).to_string_lossy().into_owned()
    };
    let load = |path: String| LoadItem {
        path,
        variation: None,
        languages: None,
    };

    // A PDF is shown as pictures: a slide for each page, shown by Opal.
    core.dispatch(load(path("handout"))).await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides, ["1", "2", "3"]);
    assert_eq!(
        live.item.as_ref().and_then(|item| item.shown_in.as_deref()),
        None
    );

    // A Keynote file opens in Keynote: a slide for each of its slides.
    core.dispatch(load(path("sermon"))).await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides, ["1", "2", "3", "4"]);
    assert_eq!(live.index, Some(0));
    assert_eq!(
        live.item.as_ref().and_then(|item| item.shown_in.as_deref()),
        Some("Keynote")
    );

    // Moving moves the app's show, and the live slide follows it.
    core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().index, Some(1));
    core.dispatch(GoToSlide { index: 3 }).await.unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().index, Some(3));
    assert_eq!(
        core.dispatch(GoToSlide { index: 4 }).await,
        Err(ApiError::SlideOutOfRange { index: 4, count: 4 })
    );
    assert!(matches!(
        core.dispatch(SetAdvance {
            seconds: Some(5.0),
            looped: false
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    // A clicker aimed at the app moves it too; Opal catches up.
    shows.moved_to(2);
    assert!(
        eventually(async || core.ask(GetLiveState {}).await.unwrap().index == Some(1)).await,
        "the live slide follows the app"
    );

    // Something else going live ends the show.
    core.dispatch(LoadSlides {
        slides: vec!["Welcome".into()],
    })
    .await
    .unwrap();
    assert!(
        eventually(async || shows.log().last().map(String::as_str) == Some("stop")).await,
        "the show stops"
    );
    assert_eq!(
        shows.log(),
        [
            // Each file is made into pictures as it is added.
            "pictures keynote",
            "pictures pdf",
            "pictures pdf",
            "open keynote .key",
            "Next",
            "Slide(4)",
            "stop"
        ]
    );
}

fn song_with(title: &str, authors: &[&str], topics: &[&str], words: &[&str]) -> Value {
    json!({
        "kind": "song",
        "title": title,
        "core": {
            "authors": authors.iter().map(|name| json!({"name": name})).collect::<Vec<_>>(),
            "topics": topics,
        },
        "content": {"sections": [{"id": "v1", "type": "verse", "slides": [words]}]}
    })
}

#[tokio::test]
async fn duplicates_are_found_and_names_tidied() {
    use opal_api::{FindDuplicates, ListSharedValues, RenameSharedValue, SharedField};

    let setup = Setup::new("tidy").await;
    let core = &setup.core;
    let grace = [
        "Amazing grace how sweet the sound",
        "That saved a wretch like me",
        "I once was lost but now am found",
    ];
    for item in [
        song_with("Amazing Grace", &["John Newton"], &["Grace"], &grace),
        // The same words under another title and spelling.
        song_with(
            "Amazing Grace (My Chains)",
            &["J. Newton"],
            &["grace"],
            &grace,
        ),
        song_with(
            "Be Thou My Vision",
            &["Mary Byrne"],
            &["Guidance"],
            &["Be thou my vision O Lord of my heart"],
        ),
    ] {
        core.dispatch(SaveItem { item }).await.unwrap();
    }

    let found = core.ask(FindDuplicates {}).await.unwrap();
    assert_eq!(found.groups.len(), 1);
    let titles: Vec<&str> = found.groups[0]
        .songs
        .iter()
        .map(|song| song.title.as_str())
        .collect();
    assert_eq!(titles, ["Amazing Grace", "Amazing Grace (My Chains)"]);
    assert!(!found.groups[0].same_title);
    assert!(found.groups[0].words > 0.99);

    let authors = core
        .ask(ListSharedValues {
            field: SharedField::Authors,
        })
        .await
        .unwrap();
    let listed: Vec<(&str, usize)> = authors
        .values
        .iter()
        .map(|v| (v.value.as_str(), v.songs))
        .collect();
    assert_eq!(
        listed,
        [("J. Newton", 1), ("John Newton", 1), ("Mary Byrne", 1)]
    );

    // Merging a spelling into another, then undoing it.
    core.dispatch(RenameSharedValue {
        field: SharedField::Authors,
        name: "J. Newton".into(),
        new_name: "John Newton".into(),
    })
    .await
    .unwrap();
    let authors = core
        .ask(ListSharedValues {
            field: SharedField::Authors,
        })
        .await
        .unwrap();
    assert_eq!(authors.values[0].value, "John Newton");
    assert_eq!(authors.values[0].songs, 2);
    core.dispatch(Undo {}).await.unwrap();
    let authors = core
        .ask(ListSharedValues {
            field: SharedField::Authors,
        })
        .await
        .unwrap();
    assert_eq!(authors.values.len(), 3);

    // Topics merge the same way; a name nobody uses is refused.
    core.dispatch(RenameSharedValue {
        field: SharedField::Topics,
        name: "grace".into(),
        new_name: "Grace".into(),
    })
    .await
    .unwrap();
    let topics = core
        .ask(ListSharedValues {
            field: SharedField::Topics,
        })
        .await
        .unwrap();
    assert_eq!(topics.values[1].value, "Guidance");
    assert_eq!(topics.values[0].songs, 2);
    assert!(matches!(
        core.dispatch(RenameSharedValue {
            field: SharedField::Topics,
            name: "Nobody".into(),
            new_name: "Grace".into(),
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
}

#[tokio::test]
async fn songs_shown_are_logged_for_the_ccli_report() {
    use opal_api::{CcliUsageReport, ExportCcliUsage, LoadItem};

    let dir = TempDir::new("ccli");
    let cache = TempDir::new("ccli-cache");
    let log = dir.0.join("data").join("ccli-usage.jsonl");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .usage_log(&log)
        .spawn();
    let library = dir.0.join("Library");
    core.dispatch(CreateLibrary {
        path: library.to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let mut grace = song("Amazing Grace");
    grace["core"] = json!({"ccli": "22025", "authors": [{"name": "John Newton"}]});
    let receipt = core.dispatch(SaveItem { item: grace }).await.unwrap();
    let path = receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { path, .. } => Some(library.join(path)),
            _ => None,
        })
        .unwrap();
    let plain = core
        .dispatch(SaveItem {
            item: song("No Number"),
        })
        .await
        .unwrap();
    let plain_path = plain
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { path, .. } => Some(library.join(path)),
            _ => None,
        })
        .unwrap();
    let load = |path: &PathBuf| LoadItem {
        path: path.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    };
    // Shown twice in a day, with a song without a number between.
    for shown in [&path, &plain_path, &path] {
        core.dispatch(load(shown)).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let mut report = core.ask(CcliUsageReport::default()).await.unwrap();
    for _ in 0..50 {
        if !report.songs.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        report = core.ask(CcliUsageReport::default()).await.unwrap();
    }
    assert_eq!(report.songs.len(), 1);
    assert_eq!(report.songs[0].ccli, "22025");
    assert_eq!(report.songs[0].times, 1);
    assert_eq!(report.songs[0].authors, ["John Newton"]);
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 1);

    // Nothing before the first use.
    let empty = core
        .ask(CcliUsageReport {
            first_day: Some("1990-01-01".into()),
            last_day: Some("1990-12-31".into()),
        })
        .await
        .unwrap();
    assert_eq!(empty.songs, []);
    assert!(matches!(
        core.ask(CcliUsageReport {
            first_day: Some("last week".into()),
            last_day: None,
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    let csv = dir.0.join("report.csv");
    core.dispatch(ExportCcliUsage {
        path: csv.to_string_lossy().into_owned(),
        first_day: None,
        last_day: None,
        times: Vec::new(),
    })
    .await
    .unwrap();
    let written = std::fs::read_to_string(&csv).unwrap();
    assert!(written.starts_with("Title,CCLI song number,"));
    assert!(written.contains("Amazing Grace,22025,John Newton,,1,"));
}

#[tokio::test]
async fn ndi_turns_on_and_off_and_is_saved() {
    use opal_api::{GetNdiStatus, GetSettings, SetNdi};

    let dir = TempDir::new("ndi");
    let settings_file = dir.0.join("config").join("settings.json");
    let core = CoreBuilder::new().settings_file(&settings_file).spawn();
    assert!(
        !core.ask(GetSettings {}).await.unwrap().ndi.on,
        "off at first"
    );
    let receipt = core.dispatch(SetNdi { on: true }).await.unwrap();
    assert!(
        receipt
            .events
            .contains(&Event::NdiSettingsChanged { on: true })
    );
    assert!(core.ask(GetSettings {}).await.unwrap().ndi.on);
    let saved = std::fs::read_to_string(&settings_file).unwrap();
    assert!(saved.contains("\"ndi\""), "{saved}");

    // Without outputs there is no NDI to use.
    let status = core.ask(GetNdiStatus {}).await.unwrap();
    assert_eq!(status, opal_api::NdiStatus::default());

    core.dispatch(SetNdi { on: false }).await.unwrap();
    assert!(!core.ask(GetSettings {}).await.unwrap().ndi.on);
}

#[tokio::test]
async fn an_ndi_stream_is_an_output_while_it_and_ndi_are_on() {
    use opal_api::{
        GetSettings, ListOutputs, NdiFrameRate, NdiResolution, OutputId, SetNdi, SetNdiStream,
    };

    let dir = TempDir::new("ndi-streams");
    let settings_file = dir.0.join("config").join("settings.json");
    let core = CoreBuilder::new().settings_file(&settings_file).spawn();
    let stream = |on: Option<bool>| SetNdiStream {
        output: Some(OutputId::ndi_stage()),
        on,
        name: None,
        resolution: None,
        frame_rate: None,
        transparent: None,
        sound: None,
    };
    let has = |list: &opal_api::OutputList, id: &OutputId| list.outputs.iter().any(|o| o.id == *id);

    // On by itself, it waits for NDI.
    core.dispatch(stream(Some(true))).await.unwrap();
    let outputs = core.ask(ListOutputs {}).await.unwrap();
    assert!(!has(&outputs, &OutputId::ndi_stage()));

    let receipt = core.dispatch(SetNdi { on: true }).await.unwrap();
    assert!(receipt.events.contains(&Event::OutputMonitorChanged {
        output: OutputId::ndi_stage(),
        monitor: None,
    }));
    let outputs = core.ask(ListOutputs {}).await.unwrap();
    assert!(has(&outputs, &OutputId::ndi_stage()));
    assert!(!has(&outputs, &OutputId::ndi_audience()));
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert!(
        settings.outputs[&OutputId::ndi_stage()].stage,
        "a stage display"
    );

    // Its settings change and are kept.
    let receipt = core
        .dispatch(SetNdiStream {
            name: Some("  Foyer  ".into()),
            resolution: Some(NdiResolution::Hd720),
            frame_rate: Some(NdiFrameRate::Fps59_94),
            ..stream(None)
        })
        .await
        .unwrap();
    let changed = receipt.events.iter().find_map(|event| match event {
        Event::NdiStreamChanged { stream, .. } => Some(stream.clone()),
        _ => None,
    });
    let changed = changed.expect("a stream change");
    assert_eq!(changed.name, "Foyer");
    assert_eq!(changed.resolution, NdiResolution::Hd720);
    let saved = std::fs::read_to_string(&settings_file).unwrap();
    assert!(saved.contains("Foyer"), "{saved}");
    assert_eq!(changed.frame_rate.fraction(), (60_000, 1001));

    // A transparent stream shows what a fill output does, and stops when
    // it is opaque again.
    let transparent = |on: bool| SetNdiStream {
        transparent: Some(on),
        ..stream(None)
    };
    core.dispatch(transparent(true)).await.unwrap();
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert!(settings.ndi.stage.transparent);
    assert_eq!(
        settings.outputs[&OutputId::ndi_stage()].keying,
        Some(opal_api::Keying::Fill)
    );
    core.dispatch(transparent(false)).await.unwrap();
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.outputs[&OutputId::ndi_stage()].keying, None);

    // A blank name and an output that isn't a stream are refused.
    let blank = SetNdiStream {
        name: Some(" ".into()),
        ..stream(None)
    };
    assert!(core.dispatch(blank).await.is_err());
    let main = SetNdiStream {
        output: Some(OutputId::main()),
        ..stream(Some(true))
    };
    assert!(core.dispatch(main).await.is_err());

    // Turning NDI off takes the stream away, but it stays on for next time.
    let receipt = core.dispatch(SetNdi { on: false }).await.unwrap();
    assert!(receipt.events.contains(&Event::OutputRemoved {
        output: OutputId::ndi_stage(),
    }));
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert!(settings.ndi.stage.on);
    assert!(!settings.ndi.audience.on);

    // Opened again with NDI on, the stream is there from the start.
    core.dispatch(SetNdi { on: true }).await.unwrap();
    drop(core);
    let core = CoreBuilder::new().settings_file(&settings_file).spawn();
    let outputs = core.ask(ListOutputs {}).await.unwrap();
    assert!(has(&outputs, &OutputId::ndi_stage()));
}

#[tokio::test]
async fn obs_settings_keep_the_password_apart() {
    use opal_api::{GetObsState, GetSettings, ObsMoment, SetObs, SetObsScene, SwitchObsScene};

    let dir = TempDir::new("obs");
    let settings_file = dir.0.join("config").join("settings.json");
    let core = CoreBuilder::new().settings_file(&settings_file).spawn();
    core.dispatch(SetObs {
        address: Some(" 127.0.0.1:4455 ".into()),
        password: Some("sekrit".into()),
    })
    .await
    .unwrap();
    core.dispatch(SetObsScene {
        moment: ObsMoment::Song,
        scene: Some("Camera and words".into()),
    })
    .await
    .unwrap();
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.obs.address.as_deref(), Some("127.0.0.1:4455"));
    assert!(settings.obs.password_set);
    assert_eq!(
        settings
            .obs
            .scenes
            .get(&ObsMoment::Song)
            .map(String::as_str),
        Some("Camera and words")
    );
    // The password is in its own file, and nowhere in the settings.
    let password_file = dir.0.join("config").join("obs-password");
    assert_eq!(std::fs::read_to_string(&password_file).unwrap(), "sekrit");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&password_file)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "only the user can read it");
    }
    assert!(
        !std::fs::read_to_string(&settings_file)
            .unwrap()
            .contains("sekrit")
    );
    assert!(!serde_json::to_string(&settings).unwrap().contains("sekrit"));
    assert_eq!(
        core.obs_connection().await.unwrap().password.as_deref(),
        Some("sekrit")
    );

    // Without a real OBS, switching says why and the state is empty.
    assert!(matches!(
        core.dispatch(SwitchObsScene {
            scene: "Camera".into()
        })
        .await,
        Err(ApiError::ObsUnavailable { .. })
    ));
    assert!(!core.ask(GetObsState {}).await.unwrap().connected);

    // Turned off, Opal keeps everything but doesn't connect.
    core.dispatch(opal_api::SetObsEnabled { enabled: false })
        .await
        .unwrap();
    assert_eq!(core.obs_connection().await, None);
    let off = core.ask(GetSettings {}).await.unwrap();
    assert!(off.obs.off);
    assert_eq!(off.obs.address.as_deref(), Some("127.0.0.1:4455"));
    core.dispatch(opal_api::SetObsEnabled { enabled: true })
        .await
        .unwrap();
    assert!(core.obs_connection().await.is_some());

    // Absent keeps the password; empty clears it.
    core.dispatch(SetObs {
        address: Some("127.0.0.1:4455".into()),
        password: None,
    })
    .await
    .unwrap();
    assert!(password_file.exists());
    core.dispatch(SetObs {
        address: None,
        password: Some(String::new()),
    })
    .await
    .unwrap();
    assert!(!password_file.exists());
    assert_eq!(core.obs_connection().await, None);
}

#[tokio::test]
async fn layout_presets_arrange_the_panels() {
    use opal_api::{ApplyLayoutPreset, GetLayout, LayoutPreset, ResetLayout};

    let core = CoreBuilder::new().spawn();
    let apply = |preset: &str| ApplyLayoutPreset {
        preset: preset.into(),
    };
    for preset in LayoutPreset::ALL {
        core.dispatch(apply(preset.name())).await.unwrap();
        let state = core.ask(GetLayout {}).await.unwrap();
        let open = state
            .groups
            .iter()
            .map(|group| group.panels.len())
            .sum::<usize>();
        // Getting ready leaves Live closed; the rest show every panel.
        let expected = if preset == LayoutPreset::Prepare {
            8
        } else {
            9
        };
        assert_eq!(open, expected, "{preset:?}");
    }
    core.dispatch(apply("workspace")).await.unwrap();
    let workspace = core.ask(GetLayout {}).await.unwrap().tree;
    core.dispatch(ResetLayout {}).await.unwrap();
    assert_eq!(core.ask(GetLayout {}).await.unwrap().tree, workspace);
}

#[tokio::test]
async fn presets_remember_how_they_were_left_and_can_be_saved() {
    use opal_api::{
        ApplyLayoutPreset, ClosePanel, DeleteLayoutPreset, GetLayout, GetSettings, PanelId,
        RenameLayoutPreset, ResetLayout, SaveLayoutPreset, SetPanelsLocked,
    };

    let core = CoreBuilder::new().spawn();
    core.dispatch(SetPanelsLocked {
        locked: Some(false),
    })
    .await
    .unwrap();
    let apply = |preset: &str| ApplyLayoutPreset {
        preset: preset.into(),
    };
    let tree = async || core.ask(GetLayout {}).await.unwrap().tree;
    core.dispatch(apply("live")).await.unwrap();
    let live = tree().await;
    core.dispatch(ClosePanel {
        panel: PanelId::new("songs"),
    })
    .await
    .unwrap();
    let left = tree().await;
    assert_ne!(left, live);

    // Away and back: Live is as it was left.
    core.dispatch(apply("workspace")).await.unwrap();
    core.dispatch(apply("live")).await.unwrap();
    assert_eq!(tree().await, left);
    // Reset puts Opal's presets back as Opal made them, and stays on the
    // preset in use: Live, as Opal made it.
    core.dispatch(ResetLayout {}).await.unwrap();
    assert_eq!(tree().await, live);
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.layout_presets.current.as_deref(), Some("live"));
    core.dispatch(apply("live")).await.unwrap();
    assert_eq!(tree().await, live);

    // The operator's own.
    core.dispatch(ClosePanel {
        panel: PanelId::new("themes"),
    })
    .await
    .unwrap();
    let mine = tree().await;
    let receipt = core
        .dispatch(SaveLayoutPreset {
            name: "Sunday".into(),
        })
        .await
        .unwrap();
    assert!(receipt.events.contains(&Event::LayoutPresetsChanged {
        current: Some("Sunday".into()),
        saved: vec!["Sunday".into()],
    }));
    core.dispatch(apply("workspace")).await.unwrap();
    core.dispatch(apply("Sunday")).await.unwrap();
    assert_eq!(tree().await, mine);
    core.dispatch(RenameLayoutPreset {
        preset: "Sunday".into(),
        new_name: "Sunday morning".into(),
    })
    .await
    .unwrap();
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(
        settings.layout_presets.current.as_deref(),
        Some("Sunday morning")
    );

    // Opal's own can't be renamed, deleted or overwritten.
    for refused in [
        core.dispatch(RenameLayoutPreset {
            preset: "live".into(),
            new_name: "Mine".into(),
        })
        .await,
        core.dispatch(DeleteLayoutPreset {
            preset: "workspace".into(),
        })
        .await,
        core.dispatch(SaveLayoutPreset {
            name: "prepare".into(),
        })
        .await,
        core.dispatch(apply("nowhere")).await,
    ] {
        assert!(matches!(refused, Err(ApiError::InvalidArguments { .. })));
    }
    core.dispatch(DeleteLayoutPreset {
        preset: "Sunday morning".into(),
    })
    .await
    .unwrap();
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.layout_presets.saved.len(), 0);
    assert_eq!(settings.layout_presets.current, None);
}

#[tokio::test]
async fn finishing_setup_is_remembered() {
    use opal_api::{FinishSetup, GetSettings};

    let dir = TempDir::new("setup");
    let file = dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    assert!(!core.ask(GetSettings {}).await.unwrap().setup_done);
    let receipt = core.dispatch(FinishSetup {}).await.unwrap();
    assert_eq!(receipt.events, [Event::SetupFinished {}]);
    // Finishing again changes nothing.
    assert_eq!(core.dispatch(FinishSetup {}).await.unwrap().events, []);
    drop(core);
    let again = CoreBuilder::new().settings_file(&file).spawn();
    assert!(again.ask(GetSettings {}).await.unwrap().setup_done);
}

#[tokio::test]
async fn preview_holds_an_entry_until_it_goes_live() {
    use opal_api::{
        AddToService, GetPreviewState, GetServiceState, GoLive, NewService, PreviewEntry,
        PreviewGoToSlide,
    };

    let setup = Setup::new("preview").await;
    let core = &setup.core;
    let song = json!({
        "kind": "song",
        "title": "Amazing Grace",
        "content": {"sections": [
            {"id": "v1", "type": "verse", "slides": [["Amazing grace"], ["That saved a wretch"]]},
            {"id": "v2", "type": "verse", "slides": [["Twas grace"]]}
        ]}
    });
    let id = added_id(&core.dispatch(SaveItem { item: song }).await.unwrap().events);
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(AddToService {
        item: id,
        variation: None,
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();
    let entry = core
        .ask(GetServiceState {})
        .await
        .unwrap()
        .service
        .unwrap()
        .entries[0]
        .id
        .clone();

    // Nothing to send live yet.
    assert_eq!(core.dispatch(GoLive {}).await, Err(ApiError::NoSlides));

    let receipt = core
        .dispatch(PreviewEntry {
            entry: entry.clone(),
        })
        .await
        .unwrap();
    assert!(receipt.events.contains(&Event::PreviewChanged {
        count: 3,
        index: Some(0),
        build: 0,
    }));
    let preview = core.ask(GetPreviewState {}).await.unwrap();
    assert_eq!(preview.item.unwrap().title, "Amazing Grace");
    assert_eq!(preview.entry.as_deref(), Some(entry.as_str()));
    // The audience sees nothing yet.
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().item, None);

    assert_eq!(
        core.dispatch(PreviewGoToSlide { index: 3 }).await,
        Err(ApiError::SlideOutOfRange { index: 3, count: 3 })
    );
    core.dispatch(PreviewGoToSlide { index: 2 }).await.unwrap();
    core.dispatch(GoLive {}).await.unwrap();

    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.item.unwrap().title, "Amazing Grace");
    assert_eq!(live.index, Some(2), "live starts at the slide chosen");
    let service = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert_eq!(service.live_entry.as_deref(), Some(entry.as_str()));
    // Preview keeps its item.
    assert_eq!(core.ask(GetPreviewState {}).await.unwrap().index, Some(2));
}

#[tokio::test]
async fn the_bundled_bibles_are_added_once() {
    use opal_api::{AddBundledBibles, ListBibles};

    let setup = Setup::new("bundled-bibles").await;
    let core = &setup.core;
    let receipt = core
        .dispatch(AddBundledBibles { bible: None })
        .await
        .unwrap();
    assert_eq!(receipt.events.len(), 3);
    let names: Vec<String> = core
        .ask(ListBibles {})
        .await
        .unwrap()
        .bibles
        .into_iter()
        .map(|b| b.abbreviation)
        .collect();
    assert_eq!(names.len(), 3);
    for abbreviation in ["WEB", "KJV", "BSB"] {
        assert!(
            names.iter().any(|n| n == abbreviation),
            "{abbreviation} in {names:?}"
        );
    }
    // Already there: nothing more is added.
    let again = core
        .dispatch(AddBundledBibles { bible: None })
        .await
        .unwrap();
    assert_eq!(again.events, []);
}

#[tokio::test]
async fn one_bundled_bible_can_be_added_on_its_own() {
    use opal_api::{AddBundledBibles, ListBibles};

    let setup = Setup::new("bundled-bible-one").await;
    let core = &setup.core;
    let receipt = core
        .dispatch(AddBundledBibles {
            bible: Some("kjv".to_owned()),
        })
        .await
        .unwrap();
    assert_eq!(receipt.events.len(), 1);
    let names: Vec<String> = core
        .ask(ListBibles {})
        .await
        .unwrap()
        .bibles
        .into_iter()
        .map(|b| b.abbreviation)
        .collect();
    assert_eq!(names, ["KJV"]);
    // One Opal doesn't ship is refused.
    assert!(
        core.dispatch(AddBundledBibles {
            bible: Some("niv".to_owned()),
        })
        .await
        .is_err()
    );
}

/// The service in the service file at `path`, as its file holds it.
fn service_in(path: &std::path::Path) -> serde_json::Value {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("manifest.json").unwrap(), &mut text).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&text).unwrap();
    let id = manifest["items"][0]["id"].as_str().unwrap().to_owned();
    let mut item = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name(&format!("items/{id}.opal")).unwrap(),
        &mut item,
    )
    .unwrap();
    serde_json::from_str(&item).unwrap()
}

/// Files that can't be read go to the library's trash from the dialog that
/// lists them, and Undo puts them back; a readable file is refused.
#[tokio::test]
async fn unreadable_files_move_to_the_trash_and_back() {
    let setup = Setup::new("unreadable").await;
    let core = &setup.core;
    core.dispatch(SaveItem { item: song("Mine") })
        .await
        .unwrap();
    let broken = setup.library().join("songs/broken.opal");
    std::fs::write(&broken, "{ not json").unwrap();
    core.dispatch(opal_api::Rescan {}).await.unwrap();
    let unreadable = |state: opal_api::LibraryState| -> Vec<String> {
        state
            .library
            .unwrap()
            .unreadable
            .into_iter()
            .map(|issue| issue.path)
            .collect()
    };
    assert_eq!(
        unreadable(core.ask(GetLibraryState {}).await.unwrap()),
        ["songs/broken.opal"]
    );

    // Only files that can't be read.
    let refused = core
        .dispatch(opal_api::TrashUnreadableFiles {
            paths: vec!["songs/mine.opal".into()],
        })
        .await;
    assert!(refused.is_err(), "{refused:?}");
    assert!(setup.library().join("songs/mine.opal").exists());

    core.dispatch(opal_api::TrashUnreadableFiles {
        paths: vec!["songs/broken.opal".into()],
    })
    .await
    .unwrap();
    assert!(!broken.exists());
    assert_eq!(
        unreadable(core.ask(GetLibraryState {}).await.unwrap()).len(),
        0
    );

    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(std::fs::read_to_string(&broken).unwrap(), "{ not json");
}

/// An item file opened from outside the library (from the file manager)
/// is added to it: under a new id when the library has that one already.
#[tokio::test]
async fn an_item_file_from_elsewhere_is_added() {
    use opal_api::{AddSongFromText, ImportFiles};

    let setup = Setup::new("item-file").await;
    let core = &setup.core;
    core.dispatch(AddSongFromText {
        text: "Verse 1\nBe thou my vision\n".into(),
        title: Some("Be Thou My Vision".into()),
    })
    .await
    .unwrap();
    let file = std::fs::read_dir(setup.library().join("songs"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|e| e == "opal"))
        .unwrap();
    let outside = setup.dir.0.join("Be Thou My Vision.opal");
    std::fs::copy(&file, &outside).unwrap();
    let receipt = core
        .dispatch(ImportFiles {
            path: outside.to_string_lossy().into_owned(),
            format: None,
        })
        .await
        .unwrap();
    assert!(receipt.events.iter().any(|event| matches!(
        event,
        Event::LibraryItemAdded { kind, .. } if kind == "song"
    )));
    let songs = std::fs::read_dir(setup.library().join("songs"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "opal"))
        .count();
    assert_eq!(songs, 2);
}

/// An EasyWorship library laid out as EasyWorship keeps it, under `root`:
/// `Easyworship/Default/v6.1/Databases/Data`, from the importer's samples,
/// with other files beside it. Returns the `Easyworship` folder.
fn easyworship_library(root: &std::path::Path) -> std::path::PathBuf {
    let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../opal-import/tests/fixtures/easyworship/ew6/Databases/Data");
    let top = root.join("Easyworship");
    let data = top.join("Default/v6.1/Databases/Data");
    std::fs::create_dir_all(&data).unwrap();
    for name in ["Songs.db", "SongWords.db"] {
        std::fs::copy(samples.join(name), data.join(name)).unwrap();
    }
    std::fs::write(data.join("Media.db"), b"not songs").unwrap();
    std::fs::create_dir_all(top.join("Default/Resources/Images")).unwrap();
    top
}

/// File › Import › EasyWorship: the library is found from the folders
/// people choose near it, the import says how far it has got as it goes,
/// and importing it again leaves out the songs already there and says so.
#[tokio::test]
async fn an_easyworship_library_is_found_and_reports_as_it_goes() {
    use opal_api::ImportFiles;

    let setup = Setup::new("easyworship").await;
    let core = &setup.core;
    let top = easyworship_library(&setup.dir.0);
    let mut events = core.subscribe();
    let import = |path: std::path::PathBuf| {
        core.dispatch(ImportFiles {
            path: path.to_string_lossy().into_owned(),
            format: Some("easyworship".into()),
        })
    };
    let summary = |receipt: &opal_api::Receipt| match receipt.events.last() {
        Some(Event::LibraryImported {
            added,
            duplicates,
            stopped,
            ..
        }) => (
            added.get("song").copied().unwrap_or(0),
            *duplicates,
            *stopped,
        ),
        other => panic!("the summary comes last: {other:?}"),
    };

    // The folder two above the version's folder.
    let receipt = import(top.clone()).await.unwrap();
    let (songs, duplicates, stopped) = summary(&receipt);
    assert!(songs > 0);
    assert_eq!((duplicates, stopped), (0, false));
    // Progress was announced, with a job to stop it by.
    let mut progress = Vec::new();
    while let Ok(record) = events.try_recv() {
        if let Event::LibraryImportProgress { job, step, .. } = record.event {
            progress.push((job, step));
        }
    }
    assert!(!progress.is_empty(), "no progress was announced");
    assert!(progress.iter().all(|(job, _)| *job > 0));
    assert!(
        progress
            .iter()
            .any(|(_, step)| *step == opal_api::ImportStep::Reading)
    );
    assert!(
        progress
            .iter()
            .any(|(_, step)| *step == opal_api::ImportStep::Adding)
    );

    // Again, from the database folder and from a file in it: every song
    // is already there, and that is said rather than nothing.
    let data = top.join("Default/v6.1/Databases/Data");
    for again in [
        top.join("Default"),
        top.join("Default/v6.1"),
        top.join("Default/v6.1/Databases"),
        data.clone(),
        data.join("Songs.db"),
        data.join("Media.db"),
    ] {
        let receipt = import(again.clone()).await.unwrap();
        assert_eq!(summary(&receipt), (0, songs, false), "{}", again.display());
    }
}

/// Every import, whether it works, fails or is the only thing running,
/// ends by saying it has finished, so a card showing its progress goes even
/// when something else started it (SongSelect, the remote, an assistant).
#[tokio::test]
async fn an_import_always_says_it_has_finished() {
    use opal_api::{ImportFiles, ImportStep};

    let setup = Setup::new("import-finished").await;
    let song = setup.dir.0.join("Made up-lyrics.txt");
    std::fs::write(
        &song,
        "Made up\n\nVerse 1\nOne made-up line\n\nCCLI Song # 123\n",
    )
    .unwrap();
    let missing = setup.dir.0.join("missing.txt");
    for (path, works) in [(song, true), (missing, false)] {
        let mut events = setup.core.subscribe();
        let path = path.to_string_lossy().into_owned();
        let result = setup
            .core
            .dispatch(ImportFiles {
                path: path.clone(),
                format: None,
            })
            .await;
        assert_eq!(result.is_ok(), works, "{result:?}");
        let mut jobs = Vec::new();
        let last = loop {
            let record = tokio::time::timeout(std::time::Duration::from_secs(5), events.recv())
                .await
                .expect("the import says it has finished")
                .unwrap();
            if let Event::LibraryImportProgress {
                job, step, path, ..
            } = record.event
            {
                jobs.push(job);
                if step == ImportStep::Finished {
                    break path;
                }
            }
        };
        assert_eq!(last, path);
        assert!(jobs.iter().all(|job| *job == jobs[0]), "{jobs:?}");
    }
}

/// A folder that isn't an EasyWorship library is refused at once, saying
/// what to choose, rather than searched file by file with nothing shown
/// (which is how File › Import › EasyWorship seemed to do nothing).
#[tokio::test]
async fn a_folder_that_isnt_an_easyworship_library_says_so() {
    use opal_api::ImportFiles;

    let setup = Setup::new("not-easyworship").await;
    let folder = setup.dir.0.join("Documents");
    std::fs::create_dir_all(folder.join("Photos")).unwrap();
    std::fs::write(folder.join("Photos/notes.txt"), "Not a song").unwrap();
    let error = setup
        .core
        .dispatch(ImportFiles {
            path: folder.to_string_lossy().into_owned(),
            format: Some("easyworship".into()),
        })
        .await
        .unwrap_err();
    assert!(
        matches!(&error, ApiError::NotImported { reason, .. } if reason == "not_easyworship"),
        "{error:?}"
    );

    // EasyWorship 2009's songs: a different database Opal can't read.
    let old = setup.dir.0.join("TNChurch/Databases/Data");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("Songs.DB"), b"\x00\x08 not SQLite").unwrap();
    std::fs::write(old.join("Songs.MB"), b"memo").unwrap();
    let error = setup
        .core
        .dispatch(ImportFiles {
            path: setup.dir.0.join("TNChurch").to_string_lossy().into_owned(),
            format: Some("easyworship".into()),
        })
        .await
        .unwrap_err();
    assert!(
        matches!(&error, ApiError::NotImported { reason, .. } if reason == "easyworship_2009"),
        "{error:?}"
    );

    // A format Opal doesn't know is a mistake in the arguments.
    assert!(matches!(
        setup
            .core
            .dispatch(ImportFiles {
                path: folder.to_string_lossy().into_owned(),
                format: Some("propresenter".into()),
            })
            .await,
        Err(ApiError::InvalidArguments { .. })
    ));
}
