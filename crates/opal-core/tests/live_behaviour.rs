//! How Preview and Live behave as the operator works
//! (`settings.set_live_behaviour`): the end of an item, clearing a blank
//! when something goes live, previewing the next service item, and
//! stopping live media, through the core.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddServiceHeading, AddToService, Blank, BlankMode, BlankToBackground, BlankToDesktop,
    ControlMedia, CreateLibrary, EndOfItem, Event, GetLiveState, GetPreviewState, GetServiceState,
    GetSettings, GoToEntry, GoToSlide, LiveBehaviour, MediaAction, NewService, NextSlide,
    PreviousSlide, SaveItem, SetLiveBehaviour, Unblank,
};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::json;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-live-{name}-{}-{}",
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

/// A core with a library and a service of three songs (two slides, one
/// slide, two slides) with a heading between the first two; and the
/// songs' entry ids, in order.
struct Setup {
    core: CoreHandle,
    entries: Vec<String>,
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
        core.dispatch(NewService {
            title: None,
            date: None,
        })
        .await
        .unwrap();
        let songs: [(&str, &[&str]); 3] = [
            ("First", &["First one", "First two"]),
            ("Second", &["Second one"]),
            ("Third", &["Third one", "Third two"]),
        ];
        for (place, (title, slides)) in songs.into_iter().enumerate() {
            let slides: Vec<Vec<&str>> = slides.iter().map(|s| vec![*s]).collect();
            let song = json!({
                "kind": "song",
                "title": title,
                "content": {"sections": [{"id": "v1", "type": "verse", "slides": slides}]}
            });
            let receipt = core.dispatch(SaveItem { item: song }).await.unwrap();
            let id = receipt
                .events
                .iter()
                .find_map(|event| match event {
                    Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                    _ => None,
                })
                .expect("the song was added");
            if place == 1 {
                core.dispatch(AddServiceHeading {
                    title: "Sermon".into(),
                    at: None,
                })
                .await
                .unwrap();
            }
            core.dispatch(AddToService {
                item: id,
                variation: None,
                at: None,
                others: Vec::new(),
            })
            .await
            .unwrap();
        }
        let entries = core
            .ask(GetServiceState {})
            .await
            .unwrap()
            .service
            .unwrap()
            .entries
            .into_iter()
            .filter(|entry| entry.kind != "heading")
            .map(|entry| entry.id)
            .collect();
        Self {
            core,
            entries,
            dir,
            _cache: cache,
        }
    }

    /// The live song's title and slide.
    async fn live(&self) -> (String, Option<usize>) {
        let live = self.core.ask(GetLiveState {}).await.unwrap();
        (
            live.item.map_or_else(String::new, |item| item.title),
            live.index,
        )
    }

    async fn show(&self, entry: usize) {
        self.core
            .dispatch(GoToEntry {
                entry: self.entries[entry].clone(),
            })
            .await
            .unwrap();
    }

    async fn at_end(&self, at_end: EndOfItem) {
        self.core
            .dispatch(SetLiveBehaviour {
                at_end: Some(at_end),
                ..behaviour()
            })
            .await
            .unwrap();
    }
}

/// A change to the behaviour that changes nothing yet.
fn behaviour() -> SetLiveBehaviour {
    SetLiveBehaviour {
        at_end: None,
        unblank_on_go_live: None,
        unblank_on_click: None,
        preview_next: None,
        double_click_live: None,
        click_previews: None,
        follow: None,
    }
}

fn title(text: &str, index: usize) -> (String, Option<usize>) {
    (text.to_owned(), Some(index))
}

#[tokio::test]
async fn the_end_of_an_item_stays_by_default() {
    let setup = Setup::new("stay").await;
    let core = &setup.core;
    assert_eq!(
        core.ask(GetSettings {}).await.unwrap().live,
        LiveBehaviour::default()
    );
    setup.show(0).await;
    core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(setup.live().await, title("First", 1));
    // Past the end is not an error: nothing changes.
    let receipt = core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(receipt.events, []);
    assert_eq!(setup.live().await, title("First", 1));
    core.dispatch(PreviousSlide {}).await.unwrap();
    assert_eq!(core.dispatch(PreviousSlide {}).await.unwrap().events, []);
    assert_eq!(setup.live().await, title("First", 0));

    // A one-slide item stays put both ways.
    setup.show(1).await;
    assert_eq!(core.dispatch(NextSlide {}).await.unwrap().events, []);
    assert_eq!(core.dispatch(PreviousSlide {}).await.unwrap().events, []);
}

#[tokio::test]
async fn the_end_of_an_item_can_go_round() {
    let setup = Setup::new("wrap").await;
    let core = &setup.core;
    setup.at_end(EndOfItem::Wrap).await;
    setup.show(0).await;
    core.dispatch(NextSlide {}).await.unwrap();
    core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(setup.live().await, title("First", 0), "round to the first");
    core.dispatch(PreviousSlide {}).await.unwrap();
    assert_eq!(setup.live().await, title("First", 1), "back to the last");

    // A one-slide item has nowhere to go round to.
    setup.show(1).await;
    assert_eq!(core.dispatch(NextSlide {}).await.unwrap().events, []);
}

#[tokio::test]
async fn the_end_of_an_item_can_move_to_the_next() {
    let setup = Setup::new("next").await;
    let core = &setup.core;
    setup.at_end(EndOfItem::NextItem).await;
    setup.show(0).await;
    core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(setup.live().await, title("First", 1));
    // On past the heading, to the next song's first slide.
    core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(setup.live().await, title("Second", 0));
    core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(setup.live().await, title("Third", 0));
    // Back from the first slide shows the last slide of the one before.
    core.dispatch(PreviousSlide {}).await.unwrap();
    assert_eq!(setup.live().await, title("Second", 0));
    core.dispatch(PreviousSlide {}).await.unwrap();
    assert_eq!(setup.live().await, title("First", 1));
    // The service's ends stay.
    core.dispatch(PreviousSlide {}).await.unwrap();
    assert_eq!(core.dispatch(PreviousSlide {}).await.unwrap().events, []);
    assert_eq!(setup.live().await, title("First", 0));
    setup.show(2).await;
    core.dispatch(NextSlide {}).await.unwrap();
    assert_eq!(core.dispatch(NextSlide {}).await.unwrap().events, []);
    assert_eq!(setup.live().await, title("Third", 1));
}

#[tokio::test]
async fn going_live_clears_a_blank() {
    let setup = Setup::new("unblank").await;
    let core = &setup.core;
    let blank = || async { core.ask(GetLiveState {}).await.unwrap().blank };

    // Off unless chosen: a blank stays when something goes live.
    core.dispatch(Blank {
        mode: BlankMode::Black,
    })
    .await
    .unwrap();
    setup.show(0).await;
    assert_eq!(blank().await, Some(BlankMode::Black));
    core.dispatch(SetLiveBehaviour {
        unblank_on_go_live: Some(true),
        ..behaviour()
    })
    .await
    .unwrap();
    // Moving between slides keeps the blank.
    core.dispatch(NextSlide {}).await.unwrap();
    core.dispatch(GoToSlide { index: 0 }).await.unwrap();
    assert_eq!(blank().await, Some(BlankMode::Black));
    // Sending something live clears it, in the same change.
    let receipt = core
        .dispatch(GoToEntry {
            entry: setup.entries[1].clone(),
        })
        .await
        .unwrap();
    assert!(
        receipt
            .events
            .contains(&Event::BlankChanged { blank: None })
    );
    assert_eq!(blank().await, None);

    // Showing the desktop stays, whatever goes live.
    core.dispatch(BlankToDesktop {}).await.unwrap();
    setup.show(2).await;
    assert_eq!(blank().await, Some(BlankMode::Desktop));

    // Turned off, a blank stays.
    core.dispatch(SetLiveBehaviour {
        unblank_on_go_live: Some(false),
        ..behaviour()
    })
    .await
    .unwrap();
    core.dispatch(BlankToBackground {}).await.unwrap();
    setup.show(0).await;
    assert_eq!(blank().await, Some(BlankMode::Background));
    core.dispatch(Unblank {}).await.unwrap();
}

#[tokio::test]
async fn the_next_item_can_wait_in_preview() {
    let setup = Setup::new("preview-next").await;
    let core = &setup.core;
    let previewed = || async { core.ask(GetPreviewState {}).await.unwrap().entry };

    // Off by default.
    setup.show(0).await;
    assert_eq!(previewed().await, None);

    let receipt = core
        .dispatch(SetLiveBehaviour {
            preview_next: Some(true),
            ..behaviour()
        })
        .await
        .unwrap();
    assert!(matches!(
        receipt.events.as_slice(),
        [Event::LiveBehaviourChanged { behaviour }] if behaviour.preview_next
    ));
    // Past the heading, the next song waits in Preview.
    setup.show(0).await;
    assert_eq!(previewed().await.as_ref(), Some(&setup.entries[1]));
    let preview = core.ask(GetPreviewState {}).await.unwrap();
    assert_eq!(preview.item.unwrap().title, "Second");
    assert!(preview.library_item.is_some(), "it can be edited");
    setup.show(1).await;
    assert_eq!(previewed().await.as_ref(), Some(&setup.entries[2]));
    // After the last, Preview keeps what it had.
    setup.show(2).await;
    assert_eq!(previewed().await.as_ref(), Some(&setup.entries[2]));
}

#[tokio::test]
async fn the_behaviour_is_remembered() {
    let setup = Setup::new("remembered").await;
    let file = setup.dir.0.join("settings.json");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    core.dispatch(SetLiveBehaviour {
        at_end: Some(EndOfItem::NextItem),
        double_click_live: Some(false),
        ..behaviour()
    })
    .await
    .unwrap();
    // The same again changes nothing.
    assert_eq!(
        core.dispatch(SetLiveBehaviour {
            at_end: Some(EndOfItem::NextItem),
            ..behaviour()
        })
        .await
        .unwrap()
        .events,
        []
    );
    drop(core);
    let again = CoreBuilder::new().settings_file(&file).spawn();
    let live = again.ask(GetSettings {}).await.unwrap().live;
    assert_eq!(live.at_end, EndOfItem::NextItem);
    assert!(!live.double_click_live);
    assert!(!live.unblank_on_go_live, "the rest keep their defaults");
    assert_eq!(
        live.follow,
        opal_api::SlideFollow::Next,
        "the slide lists show what comes next unless told otherwise"
    );
    again
        .dispatch(SetLiveBehaviour {
            follow: Some(opal_api::SlideFollow::Middle),
            ..behaviour()
        })
        .await
        .unwrap();
    drop(again);
    let third = CoreBuilder::new().settings_file(&file).spawn();
    let live = third.ask(GetSettings {}).await.unwrap().live;
    assert_eq!(live.follow, opal_api::SlideFollow::Middle);
    assert_eq!(live.at_end, EndOfItem::NextItem, "the rest stay");
}

#[tokio::test]
async fn stopping_live_media_blanks_until_it_plays() {
    let setup = Setup::new("stop").await;
    let core = &setup.core;
    let video = setup.dir.0.join("welcome.mp4");
    std::fs::write(&video, b"stand-in").unwrap();
    let receipt = core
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
    core.dispatch(opal_api::LoadItem {
        path: setup
            .dir
            .0
            .join("Library")
            .join(&path)
            .to_string_lossy()
            .into_owned(),
        variation: None,
        languages: None,
    })
    .await
    .unwrap();
    let control = |action| ControlMedia {
        action,
        seconds: None,
        volume: None,
    };
    let state = || async { core.ask(GetLiveState {}).await.unwrap() };

    core.dispatch(control(MediaAction::Stop)).await.unwrap();
    let live = state().await;
    assert!(live.media_paused);
    assert_eq!(live.blank, Some(BlankMode::Black));
    // A video stays on its one slide: past it is not an error.
    assert_eq!(core.dispatch(NextSlide {}).await.unwrap().events, []);
    // Playing again shows it.
    core.dispatch(control(MediaAction::Play)).await.unwrap();
    let live = state().await;
    assert!(!live.media_paused);
    assert_eq!(live.blank, None);

    // Looping changes neither.
    core.dispatch(control(MediaAction::Loop)).await.unwrap();
    core.dispatch(control(MediaAction::Once)).await.unwrap();
    assert_eq!(state().await.blank, None);

    // A blank the operator chose stays when it plays again.
    core.dispatch(Blank {
        mode: BlankMode::Desktop,
    })
    .await
    .unwrap();
    core.dispatch(control(MediaAction::Stop)).await.unwrap();
    core.dispatch(control(MediaAction::Play)).await.unwrap();
    assert_eq!(state().await.blank, Some(BlankMode::Desktop));
}

/// Puts service entry `entry` in Preview.
async fn preview(core: &CoreHandle, entry: &str) {
    core.dispatch(opal_api::PreviewEntry {
        entry: entry.to_owned(),
    })
    .await
    .unwrap();
}

/// Preview's title and the service entry it is linked to.
async fn previewed(core: &CoreHandle) -> (String, Option<String>) {
    let preview = core.ask(GetPreviewState {}).await.unwrap();
    (
        preview.item.map_or_else(String::new, |item| item.title),
        preview.entry,
    )
}

/// The service entry live now.
async fn live_entry(core: &CoreHandle) -> Option<String> {
    core.ask(GetServiceState {})
        .await
        .unwrap()
        .service
        .and_then(|service| service.live_entry)
}

#[tokio::test]
async fn going_live_after_a_new_service_shows_what_preview_shows() {
    let setup = Setup::new("stale-new").await;
    let core = &setup.core;
    setup.show(2).await;
    preview(core, &setup.entries[0]).await;
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    // Preview keeps the song, no longer linked to an entry.
    assert_eq!(previewed(core).await, ("First".to_owned(), None));
    core.dispatch(opal_api::GoLive {}).await.unwrap();
    assert_eq!(setup.live().await, title("First", 0));
    assert_eq!(live_entry(core).await, None);
}

#[tokio::test]
async fn going_live_after_opening_another_service_shows_what_preview_shows() {
    use opal_api::{OpenService, SaveServiceAs};

    let setup = Setup::new("stale-open").await;
    let core = &setup.core;
    let path = |name: &str| {
        setup
            .dir
            .0
            .join(format!("{name}.opal-service"))
            .to_string_lossy()
            .into_owned()
    };
    let third = core
        .ask(GetServiceState {})
        .await
        .unwrap()
        .service
        .unwrap()
        .entries
        .into_iter()
        .find(|entry| entry.id == setup.entries[2])
        .and_then(|entry| entry.item)
        .unwrap();
    core.dispatch(SaveServiceAs {
        path: path("Morning"),
        without_media: false,
    })
    .await
    .unwrap();
    // Another service, whose first entry (a different song) has the same
    // id as the first service's first.
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(AddToService {
        item: third,
        variation: None,
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();
    core.dispatch(SaveServiceAs {
        path: path("Evening"),
        without_media: false,
    })
    .await
    .unwrap();

    core.dispatch(OpenService {
        path: path("Morning"),
    })
    .await
    .unwrap();
    setup.show(1).await;
    preview(core, &setup.entries[0]).await;
    core.dispatch(OpenService {
        path: path("Evening"),
    })
    .await
    .unwrap();
    assert_eq!(previewed(core).await, ("First".to_owned(), None));
    core.dispatch(opal_api::GoLive {}).await.unwrap();
    assert_eq!(setup.live().await, title("First", 0), "not the other song");
    assert_eq!(live_entry(core).await, None);
}

#[tokio::test]
async fn going_live_after_its_entry_is_removed_shows_what_preview_shows() {
    use opal_api::{RemoveFromService, Undo};

    let setup = Setup::new("stale-remove").await;
    let core = &setup.core;
    let third = core
        .ask(GetServiceState {})
        .await
        .unwrap()
        .service
        .unwrap()
        .entries
        .into_iter()
        .find(|entry| entry.id == setup.entries[2])
        .and_then(|entry| entry.item)
        .unwrap();
    preview(core, &setup.entries[1]).await;
    core.dispatch(RemoveFromService {
        entry: setup.entries[1].clone(),
        others: Vec::new(),
    })
    .await
    .unwrap();
    assert_eq!(previewed(core).await, ("Second".to_owned(), None));
    // A new entry takes the removed one's id: Preview still shows its own
    // song.
    core.dispatch(AddToService {
        item: third,
        variation: None,
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();
    core.dispatch(opal_api::GoLive {}).await.unwrap();
    assert_eq!(setup.live().await, title("Second", 0));
    assert_eq!(live_entry(core).await, None);

    // Undoing the add takes its entry away too (after undoing going live).
    preview(core, &setup.entries[1]).await;
    assert_eq!(
        previewed(core).await,
        ("Third".to_owned(), Some(setup.entries[1].clone()))
    );
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(previewed(core).await.1, Some(setup.entries[1].clone()));
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(previewed(core).await, ("Third".to_owned(), None));
    core.dispatch(opal_api::GoLive {}).await.unwrap();
    assert_eq!(setup.live().await, title("Third", 0));
}

#[tokio::test]
async fn the_next_item_after_the_live_entry_is_removed_follows_where_it_was() {
    use opal_api::{NextItem, PreviousItem, RemoveFromService};

    let setup = Setup::new("stale-next").await;
    let core = &setup.core;
    setup.show(1).await;
    core.dispatch(RemoveFromService {
        entry: setup.entries[1].clone(),
        others: Vec::new(),
    })
    .await
    .unwrap();
    assert_eq!(live_entry(core).await, None);
    // The song stays live; the next item is the one after where it was.
    assert_eq!(setup.live().await, title("Second", 0));
    core.dispatch(NextItem {}).await.unwrap();
    assert_eq!(setup.live().await, title("Third", 0));

    setup.show(2).await;
    core.dispatch(RemoveFromService {
        entry: setup.entries[2].clone(),
        others: Vec::new(),
    })
    .await
    .unwrap();
    core.dispatch(PreviousItem {}).await.unwrap();
    assert_eq!(setup.live().await, title("First", 0));
}

#[tokio::test]
async fn the_next_item_after_another_service_opens_starts_at_its_top() {
    use opal_api::{NextItem, OpenService, SaveServiceAs};

    let setup = Setup::new("stale-next-open").await;
    let core = &setup.core;
    let file = setup
        .dir
        .0
        .join("Morning.opal-service")
        .to_string_lossy()
        .into_owned();
    core.dispatch(SaveServiceAs {
        path: file.clone(),
        without_media: false,
    })
    .await
    .unwrap();
    setup.show(1).await;
    core.dispatch(OpenService { path: file }).await.unwrap();
    assert_eq!(live_entry(core).await, None);
    core.dispatch(NextItem {}).await.unwrap();
    assert_eq!(setup.live().await, title("First", 0));
}

#[tokio::test]
async fn the_next_entry_waits_in_preview_after_a_stale_go_live() {
    let setup = Setup::new("stale-preview-next").await;
    let core = &setup.core;
    core.dispatch(SetLiveBehaviour {
        preview_next: Some(true),
        ..behaviour()
    })
    .await
    .unwrap();
    preview(core, &setup.entries[0]).await;
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    // Nothing from the new service is live, so nothing new waits.
    core.dispatch(opal_api::GoLive {}).await.unwrap();
    assert_eq!(setup.live().await, title("First", 0));
    assert_eq!(previewed(core).await, ("First".to_owned(), None));
}
