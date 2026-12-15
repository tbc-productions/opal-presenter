//! Service entries' own choices, the service's themes and the printed
//! order, through the core.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddMedia, AddToService, ApiError, CreateLibrary, Event, ExportServiceOrder, GetLiveState,
    GetServiceState, GoToEntry, NewService, SaveItem, SetServiceEntry, SetServiceTheme,
};
use opal_core::CoreBuilder;
use serde_json::{Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-entries-{name}-{}-{}",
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

fn example(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schemas/examples")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// A print port that writes the running order as text, to check what
/// reaches it.
struct TextPrinter;

impl opal_core::ports::PrintPort for TextPrinter {
    fn order_pdf(&self, sheet: &opal_core::ports::OrderSheet) -> Result<Vec<u8>, String> {
        use std::fmt::Write;
        let mut out = format!("{}\n", sheet.title);
        for row in &sheet.rows {
            let _ = writeln!(out, "{} {} {}", row.kind, row.title, row.words.join(" / "));
        }
        Ok(out.into_bytes())
    }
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

/// The transition into an item when it replaces another: none until one is
/// chosen; this computer's default (Settings › Service), unless the entry
/// (`song`, which has its own slide transition) has its own.
async fn between_items(core: &opal_core::CoreHandle, song: &str, song_at: usize) {
    let song = song.to_owned();
    let state = |core: &opal_core::CoreHandle| {
        let core = core.clone();
        async move { core.ask(GetServiceState {}).await.unwrap().service.unwrap() }
    };
    // With no transition between items chosen anywhere, the new item comes
    // in with its slides' own.
    assert_eq!(
        core.live_item()
            .borrow()
            .as_ref()
            .and_then(|item| item.item_transition.clone()),
        None
    );

    // The transition into an item when it replaces another: this
    // computer's default (Settings › Service), unless the entry has its
    // own; the slides keep theirs.
    core.dispatch(opal_api::SetDefaults {
        item_transition: Some("blur-in".into()),
        item_transition_seconds: Some(0.7),
        ..defaults_unchanged()
    })
    .await
    .unwrap();
    core.dispatch(GoToEntry {
        entry: song.clone(),
    })
    .await
    .unwrap();
    let between = |core: &opal_core::CoreHandle| {
        core.live_item().borrow().as_ref().and_then(|item| {
            item.item_transition
                .as_ref()
                .map(|t| (t.transition_type.to_string(), t.duration))
        })
    };
    assert_eq!(between(core), Some(("blur-in".to_owned(), Some(0.7))));
    core.dispatch(SetServiceEntry {
        item_transition: Some("drop-in".into()),
        item_transition_seconds: Some(1.2),
        ..change(&song)
    })
    .await
    .unwrap();
    let entry = state(core).await.entries[song_at].clone();
    let own = entry.item_transition.unwrap();
    assert_eq!((own.kind.as_str(), own.seconds), ("drop-in", Some(1.2)));
    assert_eq!(
        entry.transition.unwrap().kind,
        "slide",
        "the slides keep theirs"
    );
    core.dispatch(GoToEntry {
        entry: song.clone(),
    })
    .await
    .unwrap();
    assert_eq!(between(core), Some(("drop-in".to_owned(), Some(1.2))));
    // Cleared, the default again.
    core.dispatch(SetServiceEntry {
        item_transition: Some(String::new()),
        ..change(&song)
    })
    .await
    .unwrap();
    assert_eq!(state(core).await.entries[song_at].item_transition, None);
    assert!(matches!(
        core.dispatch(opal_api::SetDefaults {
            item_transition: Some("push".into()),
            ..defaults_unchanged()
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    core.dispatch(opal_api::SetDefaults {
        item_transition: Some(String::new()),
        ..defaults_unchanged()
    })
    .await
    .unwrap();
}

/// `settings.set_defaults` changing nothing.
fn defaults_unchanged() -> opal_api::SetDefaults {
    opal_api::SetDefaults {
        verse_numbers: None,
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
    }
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one story, from an entry's choices to its order printed"
)]
async fn entries_keep_their_own_choices() {
    let dir = TempDir::new("library");
    let cache = TempDir::new("cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .print_port(std::sync::Arc::new(TextPrinter))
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
    let picture = dir.0.join("Sunrise.png");
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&3u32.to_be_bytes());
    png.extend_from_slice(&2u32.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(&picture, &png).unwrap();
    let sunrise = added_id(
        &core
            .dispatch(AddMedia {
                paths: vec![picture.to_string_lossy().into_owned()],
            })
            .await
            .unwrap()
            .events,
    );
    let light = example("opal-light.opal");
    let light_id = light["id"].as_str().unwrap().to_owned();
    core.dispatch(SaveItem { item: light }).await.unwrap();

    core.dispatch(NewService {
        title: Some("Sunday".into()),
        date: Some("2026-12-06".into()),
    })
    .await
    .unwrap();
    // Several at once go in, in order.
    core.dispatch(AddToService {
        item: slides.clone(),
        variation: None,
        at: None,
        others: vec![grace.clone(), sunrise.clone()],
    })
    .await
    .unwrap();
    let state = || async { core.ask(GetServiceState {}).await.unwrap().service.unwrap() };
    let service = state().await;
    let titles: Vec<&str> = service.entries.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["Notices", "Amazing Grace", "Sunrise"]);
    let song = service.entries[1].id.clone();
    let song_at = 1;

    // An entry's own theme and transition; a theme must be a theme.
    assert!(
        core.dispatch(SetServiceEntry {
            theme: Some(grace.clone()),
            ..change(&song)
        })
        .await
        .is_err()
    );
    core.dispatch(SetServiceEntry {
        theme: Some(light_id.clone()),
        transition: Some("slide".into()),
        transition_seconds: Some(0.8),
        transition_direction: Some("up".into()),
        item_transition: None,
        item_transition_seconds: None,
        item_transition_direction: None,
        ..change(&song)
    })
    .await
    .unwrap();
    let entry = state().await.entries[song_at].clone();
    assert_eq!(entry.theme.as_deref(), Some(light_id.as_str()));
    let transition = entry.transition.unwrap();
    assert_eq!(
        (
            transition.kind.as_str(),
            transition.seconds,
            transition.direction.as_deref()
        ),
        ("slide", Some(0.8), Some("up"))
    );
    assert!(matches!(
        core.dispatch(SetServiceEntry {
            transition: Some("sparkle".into()),
            ..change(&song)
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    // The entry's theme is used when it goes live.
    core.dispatch(GoToEntry {
        entry: song.clone(),
    })
    .await
    .unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.item.unwrap().theme.as_deref(), Some("Opal Light"));
    // Boxed: the test's future is large enough as it is.
    Box::pin(between_items(&core, &song, song_at)).await;
    // Clearing goes back to the usual.
    core.dispatch(SetServiceEntry {
        theme: Some(String::new()),
        transition: Some(String::new()),
        ..change(&song)
    })
    .await
    .unwrap();
    let entry = state().await.entries[song_at].clone();
    assert_eq!((entry.theme, entry.transition), (None, None));
    // Start and end must make sense together.
    core.dispatch(SetServiceEntry {
        start: Some(10.0),
        end: Some(30.0),
        ..change(&song)
    })
    .await
    .unwrap();
    assert!(
        core.dispatch(SetServiceEntry {
            end: Some(5.0),
            ..change(&song)
        })
        .await
        .is_err()
    );

    // The service's own themes.
    assert!(
        core.dispatch(SetServiceTheme {
            theme: Some(grace.clone()),
            bible: false,
        })
        .await
        .is_err()
    );
    core.dispatch(SetServiceTheme {
        theme: Some(light_id.clone()),
        bible: true,
    })
    .await
    .unwrap();
    let service = state().await;
    assert_eq!(service.bible_theme.as_deref(), Some(light_id.as_str()));
    assert_eq!(service.theme, None);

    // The running order, printed with the words.
    let out = dir.0.join("order.pdf");
    core.dispatch(ExportServiceOrder {
        path: out.to_string_lossy().into_owned(),
        options: opal_api::PrintOptions {
            words: true,
            ..opal_api::PrintOptions::default()
        },
    })
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "Sunday\nslides Notices One / Two\nsong Amazing Grace Amazing grace\nmedia Sunrise \n"
    );
    // The choices are kept for next time.
    let settings = core.ask(opal_api::GetSettings {}).await.unwrap();
    assert!(settings.print.words);
    // Somewhere it can't write says so.
    assert!(matches!(
        core.dispatch(ExportServiceOrder {
            path: dir
                .0
                .join("no/such/folder/order.pdf")
                .to_string_lossy()
                .into_owned(),
            options: opal_api::PrintOptions::default(),
        })
        .await,
        Err(ApiError::FileError { .. })
    ));
}

/// The background `core`'s live item is shown with.
fn live_background(core: &opal_core::CoreHandle) -> Option<Value> {
    let shown = core.live_item().borrow().clone()?;
    let background = shown.item.theme.as_ref()?.overrides.background.as_ref()?;
    Some(serde_json::to_value(background).unwrap())
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one story: picture, live feed, then undo"
)]
async fn a_dropped_background_changes_the_entry_for_this_service_only() {
    use opal_api::{AddLiveFeed, GetItem, SetEntryBackground, Undo};

    let dir = TempDir::new("dropped");
    let cache = TempDir::new("dropped-cache");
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
    let grace = added_id(
        &core
            .dispatch(SaveItem {
                item: json!({
                    "kind": "song",
                    "title": "Amazing Grace",
                    "content": {"sections": [{"id": "v1", "type": "verse", "slides": [["Amazing grace"]]}]}
                }),
            })
            .await
            .unwrap()
            .events,
    );
    let picture = dir.0.join("Sunrise.png");
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&3u32.to_be_bytes());
    png.extend_from_slice(&2u32.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(&picture, &png).unwrap();
    let sunrise = added_id(
        &core
            .dispatch(AddMedia {
                paths: vec![picture.to_string_lossy().into_owned()],
            })
            .await
            .unwrap()
            .events,
    );
    let camera = added_id(
        &core
            .dispatch(AddLiveFeed {
                title: "Stage camera".into(),
                camera: Some("Stage camera".into()),
                url: None,
                ndi: None,
            })
            .await
            .unwrap()
            .events,
    );
    core.dispatch(NewService {
        title: Some("Sunday".into()),
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(AddToService {
        item: grace.clone(),
        variation: None,
        at: None,
        others: vec![sunrise.clone()],
    })
    .await
    .unwrap();
    let service = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    let (song, photo) = (service.entries[0].id.clone(), service.entries[1].id.clone());
    core.dispatch(GoToEntry {
        entry: song.clone(),
    })
    .await
    .unwrap();
    assert_eq!(live_background(&core), None);

    // A picture dropped on the song: its background for this service, and
    // Live shows it at once.
    let drop = |entry: &str, item: &str| SetEntryBackground {
        entry: entry.to_owned(),
        item: item.to_owned(),
    };
    core.dispatch(drop(&song, &sunrise)).await.unwrap();
    let shown = live_background(&core).expect("the dropped picture");
    assert_eq!(shown["kind"], "picture");
    assert_eq!(shown["assetName"], "Sunrise");
    assert!(shown["asset"].as_str().unwrap().starts_with("blake3:"));
    // The library's song is as it was.
    let library_song = core.ask(GetItem { id: grace.clone() }).await.unwrap();
    assert!(library_song.item.get("theme").is_none());

    // A live feed replaces it, by its camera's name.
    core.dispatch(drop(&song, &camera)).await.unwrap();
    let shown = live_background(&core).expect("the dropped feed");
    assert_eq!(shown["kind"], "feed");
    assert_eq!(shown["device"], "Stage camera");
    assert!(shown.get("asset").is_none());

    // Each drop is one step back.
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(live_background(&core).unwrap()["kind"], "picture");
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(live_background(&core), None);

    // A picture has no background of its own, and a song isn't one.
    assert!(matches!(
        core.dispatch(drop(&photo, &sunrise)).await,
        Err(ApiError::ItemHasNoTheme { .. })
    ));
    assert!(matches!(
        core.dispatch(drop(&song, &grace)).await,
        Err(ApiError::InvalidArguments { .. })
    ));
}

/// The background `core`'s preview item is shown with.
fn preview_background(core: &opal_core::CoreHandle) -> Option<Value> {
    let shown = core.preview_item().borrow().clone()?;
    let background = shown.item.theme.as_ref()?.overrides.background.as_ref()?;
    Some(serde_json::to_value(background).unwrap())
}

/// An item's id and its file's full path, from the receipt that added it.
fn added_file(library: &std::path::Path, receipt: &opal_api::Receipt) -> (String, String) {
    receipt
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, path, .. } => Some((
                id.clone(),
                library.join(path).to_string_lossy().into_owned(),
            )),
            _ => None,
        })
        .expect("an item was added")
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one story: Preview, going live, Live, then what refuses"
)]
async fn a_background_dropped_on_preview_or_live_lasts_until_something_else_shows() {
    use opal_api::{
        AddLiveFeed, GetItem, GoLive, LoadItem, PreviewItem, SetLiveBackground,
        SetPreviewBackground,
    };

    let dir = TempDir::new("shown-background");
    let cache = TempDir::new("shown-background-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .spawn();
    let library = dir.0.join("Library");
    core.dispatch(CreateLibrary {
        path: library.to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let song = |title: &str| SaveItem {
        item: json!({
            "kind": "song",
            "title": title,
            "content": {"sections": [{"id": "v1", "type": "verse", "slides": [[title]]}]}
        }),
    };
    let (grace, grace_path) = added_file(
        &library,
        &core.dispatch(song("Amazing Grace")).await.unwrap(),
    );
    let (_, other_path) = added_file(
        &library,
        &core.dispatch(song("Be Thou My Vision")).await.unwrap(),
    );
    let picture = dir.0.join("Sunrise.png");
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&3u32.to_be_bytes());
    png.extend_from_slice(&2u32.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(&picture, &png).unwrap();
    let (sunrise, sunrise_path) = added_file(
        &library,
        &core
            .dispatch(AddMedia {
                paths: vec![picture.to_string_lossy().into_owned()],
            })
            .await
            .unwrap(),
    );
    let camera = added_id(
        &core
            .dispatch(AddLiveFeed {
                title: "Stage camera".into(),
                camera: Some("Stage camera".into()),
                url: None,
                ndi: None,
            })
            .await
            .unwrap()
            .events,
    );
    let load = |path: &str| LoadItem {
        path: path.to_owned(),
        variation: None,
        languages: None,
    };
    let preview = |path: &str| PreviewItem {
        path: path.to_owned(),
        variation: None,
        languages: None,
    };

    // Nothing in Preview: nothing to put it behind.
    assert!(matches!(
        core.dispatch(SetPreviewBackground {
            item: sunrise.clone()
        })
        .await,
        Err(ApiError::NoSlides)
    ));

    // A song straight from the library, in Preview, shows over the
    // picture at once, and goes live with it.
    core.dispatch(preview(&grace_path)).await.unwrap();
    assert_eq!(preview_background(&core), None);
    core.dispatch(SetPreviewBackground {
        item: sunrise.clone(),
    })
    .await
    .unwrap();
    let shown = preview_background(&core).expect("the dropped picture");
    assert_eq!(shown["kind"], "picture");
    assert_eq!(shown["assetName"], "Sunrise");
    core.dispatch(GoLive {}).await.unwrap();
    assert_eq!(live_background(&core).unwrap()["kind"], "picture");

    // Live takes a live feed in its place, on the same song.
    core.dispatch(SetLiveBackground {
        item: camera.clone(),
    })
    .await
    .unwrap();
    let shown = live_background(&core).expect("the dropped feed");
    assert_eq!(shown["kind"], "feed");
    assert_eq!(shown["device"], "Stage camera");

    // The library's song is as it was, so showing it again shows its own.
    let library_song = core.ask(GetItem { id: grace.clone() }).await.unwrap();
    assert!(library_song.item.get("theme").is_none());
    core.dispatch(load(&other_path)).await.unwrap();
    assert_eq!(live_background(&core), None);
    core.dispatch(load(&grace_path)).await.unwrap();
    assert_eq!(live_background(&core), None);

    // A song isn't a background, and a picture shows as it is.
    assert!(matches!(
        core.dispatch(SetLiveBackground {
            item: grace.clone()
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    core.dispatch(preview(&sunrise_path)).await.unwrap();
    assert!(matches!(
        core.dispatch(SetPreviewBackground { item: sunrise }).await,
        Err(ApiError::ItemHasNoTheme { .. })
    ));
}
