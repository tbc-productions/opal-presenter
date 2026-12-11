//! The loop commands through the core: making a loop of the service's
//! entries, adding to it, keeping it in the library, changing it for one
//! service, the loop editor's changes, controlling a loop showing, and
//! the service's details.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddLoopItems, AddToLoop, AddToService, ApiError, ControlLoop, CreateLibrary, EditHere,
    EditorRequest, Event, GetEntryItem, GetItem, GetLiveState, GetPreviewState, GetServiceState,
    GoToEntry, LoopAction, LoopEnd, LoopTime, MoveLoopItems, NewLibraryLoop, NewLoop, NewService,
    OpenEditor, OpenPalette, PreviewControlLoop, PreviewEntry, RemoveLoopItems, ResetLoopItems,
    SaveItem, SaveLoopToLibrary, SetLoopItem, SetLoopRepeat, SetLoopTiming, SetLoopTransition,
    SetServiceDetails, UseLibraryCopy,
};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::{Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-loop-commands-{name}-{}-{}",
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

fn added_id(events: &[Event]) -> String {
    events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("an item was added")
}

/// A core with a library of custom slides, a web page, a countdown and a
/// song, and a service with each of them, in that order.
struct Setup {
    core: CoreHandle,
    slides: String,
    web: String,
    countdown: String,
    song: String,
    _dirs: (TempDir, TempDir),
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
        let save = |item: Value| {
            let core = core.clone();
            async move { added_id(&core.dispatch(SaveItem { item }).await.unwrap().events) }
        };
        let slides = save(json!({
            "kind": "slides",
            "title": "Welcome",
            "content": {"sections": [{"id": "s1", "type": "other", "slides": [["Welcome"]]}]},
        }))
        .await;
        let web = save(json!({
            "kind": "web",
            "title": "Notices page",
            "content": {"url": "https://example.com"},
        }))
        .await;
        let countdown = save(json!({
            "kind": "countdown",
            "title": "Starting soon",
            "content": {"seconds": 300},
        }))
        .await;
        let song = save(json!({
            "kind": "song",
            "title": "Amazing Grace",
            "content": {"sections": [{"id": "v1", "type": "verse", "slides": [["Amazing grace"]]}]}
        }))
        .await;
        core.dispatch(NewService {
            title: Some("Sunday".into()),
            date: Some("2026-12-06".into()),
        })
        .await
        .unwrap();
        for item in [&slides, &web, &countdown, &song] {
            core.dispatch(AddToService {
                item: item.clone(),
                variation: None,
                at: None,
                others: Vec::new(),
            })
            .await
            .unwrap();
        }
        Self {
            core,
            slides,
            web,
            countdown,
            song,
            _dirs: (dir, cache),
        }
    }

    async fn service(&self) -> opal_api::ServiceInfo {
        self.core
            .ask(GetServiceState {})
            .await
            .unwrap()
            .service
            .unwrap()
    }

    async fn entry_ids(&self) -> Vec<String> {
        self.service()
            .await
            .entries
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    }
}

/// The editor request in `events`.
fn requested(events: &[Event]) -> EditorRequest {
    events
        .iter()
        .find_map(|event| match event {
            Event::EditorRequested { request, .. } => Some(request.clone()),
            _ => None,
        })
        .expect("the editor was asked")
}

fn invalid(result: Result<opal_api::Receipt, ApiError>) -> String {
    match result {
        Err(ApiError::InvalidArguments { problem, .. }) => problem,
        other => panic!("expected invalid arguments, got {other:?}"),
    }
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one story, from entries to a library loop"
)]
async fn entries_become_a_loop_that_can_be_kept_in_the_library() {
    let setup = Setup::new("entries").await;
    let core = &setup.core;
    let ids = setup.entry_ids().await;

    // A song can't be in a loop: nothing changes.
    let refused = invalid(
        core.dispatch(NewLoop {
            entries: vec![ids[0].clone(), ids[3].clone()],
            title: None,
            at: None,
        })
        .await,
    );
    assert!(refused.contains("song"), "{refused}");
    assert_eq!(setup.entry_ids().await, ids);

    // Slides and the web page become one loop in the slides' place.
    core.dispatch(NewLoop {
        entries: vec![ids[1].clone(), ids[0].clone()],
        title: None,
        at: None,
    })
    .await
    .unwrap();
    let service = setup.service().await;
    assert_eq!(service.entries.len(), 3);
    let looped = &service.entries[0];
    assert_eq!(
        (looped.kind.as_str(), looped.title.as_str()),
        ("loop", "Loop")
    );
    let info = looped.looping.as_ref().expect("the loop's items");
    let items: Vec<_> = info
        .items
        .iter()
        .map(|item| (item.item.as_str(), item.kind.as_deref()))
        .collect();
    assert_eq!(
        items,
        [
            (setup.web.as_str(), Some("web")),
            (setup.slides.as_str(), Some("slides"))
        ]
    );
    assert!((info.default_seconds - 8.0).abs() < f64::EPSILON);
    assert_eq!((info.times, info.then), (None, LoopEnd::Last));

    // The countdown goes in at the end; it shows until it ends.
    let loop_entry = looped.id.clone();
    core.dispatch(AddToLoop {
        loop_entry: loop_entry.clone(),
        entries: vec![service.entries[1].id.clone()],
    })
    .await
    .unwrap();
    let service = setup.service().await;
    assert_eq!(service.entries.len(), 2);
    let info = service.entries[0].looping.clone().unwrap();
    assert_eq!(info.items.len(), 3);
    assert_eq!(info.items[2].item, setup.countdown);
    assert!(info.items[2].until_end);
    assert!(!info.items[0].until_end);
    // A loop can't go inside itself, nor a song.
    assert!(matches!(
        core.dispatch(AddToLoop {
            loop_entry: loop_entry.clone(),
            entries: vec![loop_entry.clone()],
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    assert!(matches!(
        core.dispatch(AddToLoop {
            loop_entry: loop_entry.clone(),
            entries: vec![service.entries[1].id.clone()],
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    // Changed for this service: its title and its loop.
    let details = core
        .ask(GetEntryItem {
            entry: loop_entry.clone(),
        })
        .await
        .unwrap();
    assert_eq!(details.info.kind, "loop");
    let mut item = details.item;
    item["title"] = json!("Before the service");
    item["content"]["defaults"] = json!({"seconds": 12});
    core.dispatch(EditHere {
        entry: loop_entry.clone(),
        item,
    })
    .await
    .unwrap();
    let service = setup.service().await;
    assert_eq!(service.entries[0].title, "Before the service");
    let info = service.entries[0].looping.clone().unwrap();
    assert!((info.default_seconds - 12.0).abs() < f64::EPSILON);
    // Only a library loop goes back to the library's.
    assert!(matches!(
        core.dispatch(UseLibraryCopy {
            entry: loop_entry.clone(),
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    // Kept in the library: the entry shows the library's loop.
    let receipt = core
        .dispatch(SaveLoopToLibrary {
            entry: loop_entry.clone(),
        })
        .await
        .unwrap();
    assert!(
        receipt
            .events
            .iter()
            .any(|event| matches!(event, Event::ServiceChanged { .. }))
    );
    let service = setup.service().await;
    let entry = &service.entries[0];
    assert_eq!(entry.kind, "item");
    assert_eq!(entry.item_kind.as_deref(), Some("loop"));
    assert_eq!(entry.title, "Before the service");
    let library = entry.item.clone().unwrap();
    let kept = core
        .ask(GetItem {
            id: library.clone(),
        })
        .await
        .unwrap();
    assert_eq!(kept.info.kind, "loop");
    assert_eq!(kept.item["content"]["items"].as_array().unwrap().len(), 3);
    assert_eq!(entry.looping.as_ref().unwrap().items.len(), 3);
    assert!(!entry.own_copy);
    // Saving it again is refused: it is in the library now.
    assert!(matches!(
        core.dispatch(SaveLoopToLibrary {
            entry: loop_entry.clone(),
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    // The song added to the library's loop goes in its own copy for this
    // service only… which a song can't be; a new entry of slides can.
    core.dispatch(AddToService {
        item: setup.slides.clone(),
        variation: None,
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();
    let slides_entry = setup.service().await.entries.last().unwrap().id.clone();
    core.dispatch(AddToLoop {
        loop_entry: loop_entry.clone(),
        entries: vec![slides_entry],
    })
    .await
    .unwrap();
    let service = setup.service().await;
    let entry = &service.entries[0];
    assert!(entry.own_copy);
    assert_eq!(entry.looping.as_ref().unwrap().items.len(), 4);
    let kept = core.ask(GetItem { id: library }).await.unwrap();
    assert_eq!(kept.item["content"]["items"].as_array().unwrap().len(), 3);
    // The library's loop again.
    core.dispatch(UseLibraryCopy {
        entry: loop_entry.clone(),
    })
    .await
    .unwrap();
    let service = setup.service().await;
    assert!(!service.entries[0].own_copy);
    assert_eq!(service.entries[0].looping.as_ref().unwrap().items.len(), 3);
}

#[tokio::test]
async fn an_empty_loop_and_a_library_loop() {
    let setup = Setup::new("empty").await;
    let core = &setup.core;
    core.dispatch(NewLoop {
        entries: Vec::new(),
        title: Some("Notices".into()),
        at: Some(1),
    })
    .await
    .unwrap();
    let service = setup.service().await;
    assert_eq!(service.entries.len(), 5);
    assert_eq!(service.entries[1].kind, "loop");
    assert_eq!(service.entries[1].title, "Notices");
    assert_eq!(
        service.entries[1].looping.as_ref().unwrap().items,
        Vec::<opal_api::LoopItemInfo>::new()
    );

    let receipt = core
        .dispatch(NewLibraryLoop {
            title: "Before the service".into(),
        })
        .await
        .unwrap();
    let id = added_id(&receipt.events);
    let made = core.ask(GetItem { id }).await.unwrap();
    assert_eq!(made.info.kind, "loop");
    assert_eq!(made.info.title, "Before the service");
    assert!(matches!(
        core.dispatch(NewLibraryLoop { title: " ".into() }).await,
        Err(ApiError::InvalidArguments { .. })
    ));
}

#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one arm for each change")]
async fn the_loop_editor_is_asked_for_each_change() {
    let setup = Setup::new("editor").await;
    let core = &setup.core;
    let ids = setup.entry_ids().await;
    core.dispatch(NewLoop {
        entries: vec![ids[0].clone(), ids[1].clone(), ids[2].clone()],
        title: None,
        at: None,
    })
    .await
    .unwrap();
    let loop_entry = setup.service().await.entries[0].id.clone();

    // Nothing open: nothing to change.
    assert!(matches!(
        core.dispatch(RemoveLoopItems {
            items: vec!["i1".into()],
        })
        .await,
        Err(ApiError::NothingInEditor)
    ));
    // A loop only in this service opens by its entry.
    core.dispatch(OpenEditor {
        id: String::new(),
        entry: Some(loop_entry.clone()),
    })
    .await
    .unwrap();

    let receipt = core
        .dispatch(AddLoopItems {
            items: vec![setup.slides.clone()],
            at: Some(0),
        })
        .await
        .unwrap();
    match requested(&receipt.events) {
        EditorRequest::LoopAddItems { items, at } => {
            assert_eq!(at, Some(0));
            assert_eq!(items[0].item, setup.slides);
            assert_eq!(
                (items[0].title.as_str(), items[0].kind.as_str()),
                ("Welcome", "slides")
            );
        }
        other => panic!("{other:?}"),
    }
    // A song can't be added.
    let refused = invalid(
        core.dispatch(AddLoopItems {
            items: vec![setup.song.clone()],
            at: None,
        })
        .await,
    );
    assert!(refused.contains("song"), "{refused}");

    let receipt = core
        .dispatch(RemoveLoopItems {
            items: vec!["i2".into()],
        })
        .await
        .unwrap();
    assert_eq!(
        requested(&receipt.events),
        EditorRequest::LoopRemoveItems {
            items: vec!["i2".into()]
        }
    );
    let receipt = core
        .dispatch(MoveLoopItems {
            items: vec!["i3".into()],
            to: 0,
        })
        .await
        .unwrap();
    assert_eq!(
        requested(&receipt.events),
        EditorRequest::LoopMoveItems {
            items: vec!["i3".into()],
            to: 0
        }
    );

    // Timing: seconds, Until it ends (the countdown, i3), the Default.
    let timing = |items: Vec<&str>, all, seconds, until_end, default| SetLoopTiming {
        items: items.into_iter().map(str::to_owned).collect(),
        all,
        seconds,
        until_end,
        default,
    };
    let receipt = core
        .dispatch(timing(vec!["i1"], false, Some(12.0), false, false))
        .await
        .unwrap();
    assert_eq!(
        requested(&receipt.events),
        EditorRequest::LoopSetTiming {
            items: vec!["i1".into()],
            all: false,
            time: LoopTime::Seconds(12.0)
        }
    );
    core.dispatch(timing(vec!["i3"], false, None, true, false))
        .await
        .unwrap();
    // Not for custom slides, nor as the loop's Default.
    let refused = invalid(
        core.dispatch(timing(vec!["i1"], false, None, true, false))
            .await,
    );
    assert!(refused.contains("until they end"), "{refused}");
    invalid(core.dispatch(timing(vec![], true, None, true, false)).await);
    invalid(
        core.dispatch(timing(vec![], false, Some(8.0), false, false))
            .await,
    );
    invalid(
        core.dispatch(timing(vec!["i1"], false, Some(0.1), false, false))
            .await,
    );
    invalid(
        core.dispatch(timing(vec!["i1"], false, Some(5.0), false, true))
            .await,
    );
    let receipt = core
        .dispatch(timing(vec![], true, None, false, true))
        .await
        .unwrap();
    assert_eq!(
        requested(&receipt.events),
        EditorRequest::LoopSetTiming {
            items: Vec::new(),
            all: true,
            time: LoopTime::Default
        }
    );

    // Transitions.
    let receipt = core
        .dispatch(SetLoopTransition {
            items: vec!["i1".into()],
            all: false,
            transition: Some("slide".into()),
            transition_seconds: Some(0.8),
            transition_direction: Some("left".into()),
            default: false,
        })
        .await
        .unwrap();
    match requested(&receipt.events) {
        EditorRequest::LoopSetTransition {
            transition: Some(transition),
            ..
        } => {
            assert_eq!(transition.kind, "slide");
            assert_eq!(transition.direction.as_deref(), Some("left"));
        }
        other => panic!("{other:?}"),
    }
    invalid(
        core.dispatch(SetLoopTransition {
            items: vec!["i1".into()],
            all: false,
            transition: Some("sideways".into()),
            transition_seconds: None,
            transition_direction: None,
            default: false,
        })
        .await,
    );

    let receipt = core
        .dispatch(ResetLoopItems {
            items: vec!["i1".into(), "i3".into()],
        })
        .await
        .unwrap();
    assert!(matches!(
        requested(&receipt.events),
        EditorRequest::LoopResetItems { .. }
    ));
    let receipt = core
        .dispatch(SetLoopRepeat {
            times: Some(3),
            then: LoopEnd::Next,
        })
        .await
        .unwrap();
    assert_eq!(
        requested(&receipt.events),
        EditorRequest::LoopSetRepeat {
            times: Some(3),
            then: LoopEnd::Next
        }
    );
    invalid(
        core.dispatch(SetLoopRepeat {
            times: Some(0),
            then: LoopEnd::Last,
        })
        .await,
    );

    // A countdown can end the loop; a web page (i2) has no pages.
    let receipt = core
        .dispatch(SetLoopItem {
            item: "i3".into(),
            pages: None,
            sound: None,
            ends_loop: Some(true),
        })
        .await
        .unwrap();
    assert!(matches!(
        requested(&receipt.events),
        EditorRequest::LoopSetItem {
            ends_loop: Some(true),
            ..
        }
    ));
    let refused = invalid(
        core.dispatch(SetLoopItem {
            item: "i2".into(),
            pages: Some("1-3".into()),
            sound: None,
            ends_loop: None,
        })
        .await,
    );
    assert!(refused.contains("pages"), "{refused}");
    invalid(
        core.dispatch(SetLoopItem {
            item: "i3".into(),
            pages: None,
            sound: None,
            ends_loop: None,
        })
        .await,
    );

    // A song open in the editor has no loop to change.
    core.dispatch(OpenEditor {
        id: setup.song.clone(),
        entry: None,
    })
    .await
    .unwrap();
    let refused = invalid(
        core.dispatch(ResetLoopItems {
            items: vec!["i1".into()],
        })
        .await,
    );
    assert!(refused.contains("no loop"), "{refused}");
}

#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one story, Live then Preview")]
async fn a_loop_showing_is_controlled_and_reported() {
    let setup = Setup::new("control").await;
    let core = &setup.core;
    let ids = setup.entry_ids().await;
    core.dispatch(NewLoop {
        entries: vec![ids[0].clone(), ids[1].clone()],
        title: None,
        at: None,
    })
    .await
    .unwrap();
    let loop_entry = setup.service().await.entries[0].id.clone();

    // No loop shows yet.
    assert!(matches!(
        core.dispatch(ControlLoop {
            action: LoopAction::Pause,
            on: None,
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().looping, None);

    core.dispatch(GoToEntry {
        entry: loop_entry.clone(),
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    let status = live.looping.expect("the live loop's state");
    assert_eq!((status.items, status.round, status.paused), (2, 1, false));

    core.dispatch(ControlLoop {
        action: LoopAction::Pause,
        on: None,
    })
    .await
    .unwrap();
    assert!(
        core.ask(GetLiveState {})
            .await
            .unwrap()
            .looping
            .unwrap()
            .paused
    );
    core.dispatch(ControlLoop {
        action: LoopAction::Repeat,
        on: Some(false),
    })
    .await
    .unwrap();
    assert!(
        !core
            .ask(GetLiveState {})
            .await
            .unwrap()
            .looping
            .unwrap()
            .repeat
    );
    // `repeat` needs `on`, and only `repeat` takes it.
    invalid(
        core.dispatch(ControlLoop {
            action: LoopAction::Repeat,
            on: None,
        })
        .await,
    );
    invalid(
        core.dispatch(ControlLoop {
            action: LoopAction::Play,
            on: Some(true),
        })
        .await,
    );
    core.dispatch(ControlLoop {
        action: LoopAction::Stop,
        on: None,
    })
    .await
    .unwrap();
    assert!(
        core.ask(GetLiveState {})
            .await
            .unwrap()
            .looping
            .unwrap()
            .finished
    );

    // In Preview, it waits to be played.
    core.dispatch(PreviewEntry { entry: loop_entry })
        .await
        .unwrap();
    let preview = core.ask(GetPreviewState {}).await.unwrap();
    assert!(preview.looping.unwrap().paused);
    core.dispatch(PreviewControlLoop {
        action: LoopAction::Play,
        on: None,
    })
    .await
    .unwrap();
    assert!(
        !core
            .ask(GetPreviewState {})
            .await
            .unwrap()
            .looping
            .unwrap()
            .paused
    );
}

#[tokio::test]
async fn the_service_details_and_the_search_scope() {
    let setup = Setup::new("details").await;
    let core = &setup.core;
    core.dispatch(SetServiceDetails {
        title: None,
        date: Some("2026-12-13".into()),
        time: Some("18:30".into()),
    })
    .await
    .unwrap();
    let service = setup.service().await;
    assert_eq!(service.date.as_deref(), Some("2026-12-13"));
    assert_eq!(service.time.as_deref(), Some("18:30"));
    invalid(
        core.dispatch(SetServiceDetails {
            title: None,
            date: Some("13/12/2026".into()),
            time: None,
        })
        .await,
    );
    core.dispatch(SetServiceDetails {
        title: Some("Carols".into()),
        date: None,
        time: None,
    })
    .await
    .unwrap();
    assert_eq!(setup.service().await.title, "Carols");

    let receipt = core
        .dispatch(OpenPalette {
            scope: Some("media".into()),
        })
        .await
        .unwrap();
    assert!(receipt.events.iter().any(|event| matches!(
        event,
        Event::PaletteOpened { scope: Some(scope) } if scope == "media"
    )));
    invalid(
        core.dispatch(OpenPalette {
            scope: Some("hymn".into()),
        })
        .await,
    );
}

/// The Loops tab shows a library loop's items under it, from
/// `library.loop_items`.
#[tokio::test]
async fn a_library_loops_items_are_listed() {
    let setup = Setup::new("loop-items").await;
    let core = &setup.core;
    let receipt = core
        .dispatch(SaveItem {
            item: json!({
                "kind": "loop",
                "title": "Before the service",
                "content": {
                    "defaults": {"seconds": 8},
                    "items": [
                        {"id": "i1", "item": setup.slides, "title": "Welcome", "seconds": 5},
                        {"id": "i2", "item": setup.countdown, "title": "Starting soon"},
                        {"id": "i3", "item": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10", "title": "Gone"}
                    ]
                }
            }),
        })
        .await
        .unwrap();
    let id = added_id(&receipt.events);
    let looping = core.ask(opal_api::GetLoopItems { id }).await.unwrap();
    assert!((looping.default_seconds - 8.0).abs() < f64::EPSILON);
    let items: Vec<_> = looping
        .items
        .iter()
        .map(|item| {
            (
                item.title.as_str(),
                item.kind.as_deref(),
                item.seconds,
                item.until_end,
                item.missing,
            )
        })
        .collect();
    assert_eq!(
        items,
        [
            ("Welcome", Some("slides"), Some(5.0), false, false),
            ("Starting soon", Some("countdown"), None, true, false),
            ("Gone", None, None, false, true),
        ]
    );
    // Anything else is not a loop.
    assert!(matches!(
        core.ask(opal_api::GetLoopItems {
            id: setup.song.clone()
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
}
