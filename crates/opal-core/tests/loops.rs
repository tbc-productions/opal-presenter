//! Loops through the core: a library loop going live as its items, one
//! after another, and a copy of it changed for one service.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddToService, CreateLibrary, EditHere, Event, GetLiveState, GetServiceState, GoToEntry,
    NewService, SaveItem, UseLibraryCopy,
};
use opal_core::CoreBuilder;
use opal_core::loops::SlotTime;
use opal_model::theme::ThemeLevel;
use serde_json::{Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-loops-{name}-{}-{}",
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

/// How long each live slide shows, from the live loop's plan.
fn times(core: &opal_core::CoreHandle) -> Vec<f64> {
    let live = core
        .live_item()
        .borrow()
        .clone()
        .expect("something is live");
    let plan = live.looping.clone().expect("a loop is live");
    plan.slides
        .iter()
        .map(|slide| match slide.time {
            SlotTime::Seconds(seconds) => seconds,
            _ => -1.0,
        })
        .collect()
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one story, from a library loop to the service's own"
)]
async fn a_loop_goes_live_as_its_items_and_can_change_for_one_service() {
    let dir = TempDir::new("library");
    let cache = TempDir::new("cache");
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
    let welcome = save(json!({
        "kind": "slides",
        "title": "Welcome",
        "content": {"sections": [{"id": "s1", "type": "other", "slides": [["Welcome"]]}]},
    }))
    .await;
    let notices = save(json!({
        "kind": "slides",
        "title": "Notices",
        "content": {"sections": [{"id": "s1", "type": "other", "slides": [["One"], ["Two"]]}]},
    }))
    .await;
    let grace = save(json!({
        "kind": "song",
        "title": "Amazing Grace",
        "content": {"sections": [{"id": "v1", "type": "verse", "slides": [["Amazing grace"]]}]}
    }))
    .await;
    let looped = json!({
        "kind": "loop",
        "title": "Before the service",
        "content": {
            "defaults": {"seconds": 6},
            "repeat": {"times": 2, "then": "next"},
            "items": [
                {"id": "i1", "item": welcome, "title": "Welcome"},
                {"id": "i2", "item": notices, "title": "Notices", "seconds": 10},
                // A song can't be in a loop, and an item the library no
                // longer has is left out.
                {"id": "i3", "item": grace, "title": "Amazing Grace"},
                {"id": "i4", "item": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7aff", "title": "Gone"},
            ],
        },
    });
    let loop_id = save(looped.clone()).await;

    core.dispatch(NewService {
        title: Some("Sunday".into()),
        date: Some("2026-12-06".into()),
    })
    .await
    .unwrap();
    for item in [&loop_id, &grace] {
        core.dispatch(AddToService {
            item: item.clone(),
            variation: None,
            at: None,
            others: Vec::new(),
        })
        .await
        .unwrap();
    }
    let service = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    let entry = service.entries[0].clone();
    assert_eq!(entry.kind, "item");
    assert_eq!(entry.item_kind.as_deref(), Some("loop"));

    core.dispatch(GoToEntry {
        entry: entry.id.clone(),
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides, ["Welcome", "One", "Two"]);
    assert_eq!(live.index, Some(0));
    assert_eq!(live.advance, None, "the loop moves on, not the entry");
    assert_eq!(times(&core), [6.0, 10.0, 10.0]);

    // Changed for this service only: the copy shows, the library's stays.
    let mut own = core
        .ask(opal_api::GetItem {
            id: loop_id.clone(),
        })
        .await
        .unwrap()
        .item;
    own["content"]["items"] =
        json!([{"id": "i2", "item": notices, "title": "Notices", "seconds": 4}]);
    core.dispatch(EditHere {
        entry: entry.id.clone(),
        item: own,
    })
    .await
    .unwrap();
    let service = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert!(service.entries[0].own_copy);
    core.dispatch(GoToEntry {
        entry: entry.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        core.ask(GetLiveState {}).await.unwrap().slides,
        ["One", "Two"]
    );
    assert_eq!(times(&core), [4.0, 4.0]);
    core.dispatch(UseLibraryCopy {
        entry: entry.id.clone(),
    })
    .await
    .unwrap();
    core.dispatch(GoToEntry {
        entry: entry.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().slides.len(), 3);

    // A song isn't a loop's to copy.
    assert!(
        core.dispatch(EditHere {
            entry: service.entries[1].id.clone(),
            item: looped,
        })
        .await
        .is_err()
    );
    // A loop kept in the service alone goes live the same way.
    let service_file = dir.0.join("Evening.opal-service");
    let evening = json!({
        "format": "opal-item",
        "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a40",
        "kind": "service",
        "title": "Evening",
        "created": "2026-12-05T09:00:00+11:00",
        "modified": "2026-12-05T09:00:00+11:00",
        "core": {"date": "2026-12-06"},
        "metadata": {},
        "content": {"entries": [{
            "id": "e1",
            "type": "loop",
            "title": "Before the service",
            "loop": {
                "defaults": {"seconds": 5},
                "items": [
                    {"id": "i1", "item": notices, "title": "Notices"},
                    {"id": "i2", "item": welcome, "title": "Welcome"},
                ],
            },
        }]},
    });
    let other_cache = TempDir::new("pack-cache");
    let (library, _) = opal_library::Library::open(
        &dir.0.join("Library"),
        &opal_library::Options::new(&other_cache.0),
    )
    .unwrap();
    let evening = opal_model::Item::from_slice(&serde_json::to_vec(&evening).unwrap())
        .unwrap()
        .item;
    library
        .write_service_file(&evening, &service_file, false, ThemeLevel::Item)
        .unwrap();
    core.dispatch(opal_api::OpenService {
        path: service_file.to_string_lossy().into_owned(),
    })
    .await
    .unwrap();
    let opened = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert_eq!(opened.entries[0].kind, "loop");
    core.dispatch(GoToEntry { entry: "e1".into() })
        .await
        .unwrap();
    assert_eq!(
        core.ask(GetLiveState {}).await.unwrap().slides,
        ["One", "Two", "Welcome"]
    );
    assert_eq!(times(&core), [5.0, 5.0, 5.0]);
}

/// A new, empty loop (the Service panel's + › Loop) shows in Preview as
/// its title with no slides, not as a problem; it can't go live until it
/// has items, and it keeps its place as the service changes around it.
#[tokio::test]
async fn an_empty_loop_previews_without_a_problem() {
    use opal_api::{
        AddServiceHeading, ApiError, GetPreviewState, GoToEntry, MoveInService, NewLoop,
        PreviewEntry,
    };

    let dir = TempDir::new("empty");
    let cache = TempDir::new("empty-cache");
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
    core.dispatch(NewService {
        title: Some("Sunday".into()),
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(NewLoop {
        entries: Vec::new(),
        title: Some("Notices".into()),
        at: None,
    })
    .await
    .unwrap();
    let entry = || async {
        core.ask(GetServiceState {})
            .await
            .unwrap()
            .service
            .unwrap()
            .entries
            .into_iter()
            .find(|e| e.kind == "loop")
            .unwrap()
            .id
    };
    let id = entry().await;
    core.dispatch(PreviewEntry { entry: id.clone() })
        .await
        .unwrap();
    let preview = core.ask(GetPreviewState {}).await.unwrap();
    assert_eq!(preview.item.as_ref().unwrap().title, "Notices");
    assert_eq!(preview.slides.len(), 0);
    assert_eq!(preview.index, None);
    assert_eq!(preview.entry.as_deref(), Some(id.as_str()));
    // Live needs slides.
    assert!(matches!(
        core.dispatch(GoToEntry { entry: id.clone() }).await,
        Err(ApiError::ItemHasNoSlides { .. })
    ));

    // Other changes to the service leave the loop's id as it was.
    core.dispatch(AddServiceHeading {
        title: "Welcome".into(),
        at: Some(0),
    })
    .await
    .unwrap();
    core.dispatch(MoveInService {
        entry: id.clone(),
        to: 0,
        others: Vec::new(),
    })
    .await
    .unwrap();
    assert_eq!(entry().await, id);
    core.dispatch(PreviewEntry { entry: id.clone() })
        .await
        .unwrap();
    core.dispatch(EditHere {
        entry: id.clone(),
        item: json!({
            "format": "opal-item",
            "version": 1,
            "id": "01a24725-b37e-7509-88c3-55de474b5b96",
            "kind": "loop",
            "title": "Notices",
            "content": {"items": []},
        }),
    })
    .await
    .unwrap();
}
