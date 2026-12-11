//! Settings › Songs, through the core: songs shown in capitals, and
//! saving a song updating the open service (and Preview and Live) or the
//! service keeping its own copy. Also OpenLyrics export from the library,
//! and reading a song from a file for the editor.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddToService, CreateLibrary, Event, ExportOpenLyrics, GetItem, GetLiveState, GetServiceState,
    GetSettings, GoToEntry, GoToSlide, NewService, PreviewEntry, SaveItem, SetDefaults,
};
use opal_core::{CoreBuilder, CoreHandle};
use opal_model::text::{Caps, Line, RunBody};
use serde_json::{Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-song-options-{name}-{}-{}",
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
    song: String,
    entry: String,
    dir: TempDir,
    _cache: TempDir,
    _config: TempDir,
}

/// A library with one song, a service with the song in it, and the song
/// live from the service on its second slide.
async fn setup() -> Setup {
    let dir = TempDir::new("library");
    let cache = TempDir::new("cache");
    let config = TempDir::new("config");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .settings_file(config.0.join("settings.json"))
        .spawn();
    core.dispatch(CreateLibrary {
        path: dir.0.join("Library").to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let events = core
        .dispatch(SaveItem {
            item: json!({
                "kind": "song",
                "title": "Amazing Grace",
                "core": {"authors": [{"name": "John Newton", "role": "words"}], "ccli": "22025"},
                "content": {"sections": [
                    {"id": "v1", "type": "verse", "slides": [["Amazing grace"], ["How sweet the sound"]]},
                    {"id": "c", "type": "chorus", "slides": [["My chains are gone"]]}
                ]}
            }),
        })
        .await
        .unwrap()
        .events;
    let song = events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    core.dispatch(NewService {
        title: Some("Sunday".into()),
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(AddToService {
        item: song.clone(),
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
    core.dispatch(GoToEntry {
        entry: entry.clone(),
    })
    .await
    .unwrap();
    core.dispatch(GoToSlide { index: 1 }).await.unwrap();
    Setup {
        core,
        song,
        entry,
        dir,
        _cache: cache,
        _config: config,
    }
}

/// Saves the song with its first slide's words changed to `words`.
async fn edit(core: &CoreHandle, song: &str, words: &str) -> Vec<Event> {
    let mut item: Value = core
        .ask(GetItem {
            id: song.to_owned(),
        })
        .await
        .unwrap()
        .item;
    item["content"]["sections"][0]["slides"][1] = json!([words]);
    core.dispatch(SaveItem { item }).await.unwrap().events
}

async fn live_texts(core: &CoreHandle) -> (Vec<String>, Option<usize>) {
    let live = core.ask(GetLiveState {}).await.unwrap();
    (live.slides, live.index)
}

/// Whether every run of words the outputs draw is in capitals.
fn all_capitals(core: &CoreHandle, preview: bool) -> bool {
    let shown = if preview {
        core.preview_item().borrow().clone()
    } else {
        core.live_item().borrow().clone()
    }
    .expect("something is shown");
    shown
        .slides
        .iter()
        .flat_map(|slide| &slide.primary.lines)
        .all(|line| match line {
            Line::Runs(runs) => runs
                .iter()
                .filter(|run| matches!(run.body, RunBody::Text(_)))
                .all(|run| run.marks.caps == Some(Caps::All)),
            _ => false,
        })
}

#[tokio::test]
async fn songs_show_in_capitals_without_changing_the_song() {
    let Setup {
        core,
        song,
        entry,
        dir: _dir,
        _cache,
        _config,
    } = setup().await;
    core.dispatch(PreviewEntry {
        entry: entry.clone(),
    })
    .await
    .unwrap();
    assert!(!all_capitals(&core, false));
    let defaults = core
        .dispatch(SetDefaults {
            song_capitals: Some(true),
            ..Default::default()
        })
        .await
        .unwrap()
        .events;
    assert!(defaults.iter().any(|e| matches!(
        e,
        Event::DefaultsChanged { defaults } if defaults.song_capitals
    )));
    // Live and Preview change at once, on the same slide.
    assert!(all_capitals(&core, false));
    assert!(all_capitals(&core, true));
    assert_eq!(live_texts(&core).await.1, Some(1));
    // The words people read in the panels and the song itself are as
    // written.
    assert_eq!(live_texts(&core).await.0[0], "Amazing grace");
    let item = core.ask(GetItem { id: song }).await.unwrap().item;
    assert!(!item.to_string().contains("caps"));
    // Going live again keeps them in capitals; turning it off shows them
    // as written.
    core.dispatch(GoToEntry { entry }).await.unwrap();
    assert!(all_capitals(&core, false));
    core.dispatch(SetDefaults {
        song_capitals: Some(false),
        ..Default::default()
    })
    .await
    .unwrap();
    assert!(!all_capitals(&core, false));
}

#[tokio::test]
async fn saving_a_song_updates_the_service_preview_and_live() {
    let Setup {
        core,
        song,
        entry,
        dir: _dir,
        _cache,
        _config,
    } = setup().await;
    core.dispatch(PreviewEntry { entry }).await.unwrap();
    assert!(
        core.ask(GetSettings {})
            .await
            .unwrap()
            .defaults
            .update_service_on_edit
    );
    let events = edit(&core, &song, "How sweet the sound of it").await;
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::LibraryItemChanged { .. }))
    );
    let (texts, index) = live_texts(&core).await;
    assert_eq!(texts[1], "How sweet the sound of it");
    assert_eq!(index, Some(1), "Live stays on its slide");
    let preview = core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert_eq!(preview.slides[1], "How sweet the sound of it");
}

#[tokio::test]
async fn with_updates_off_the_service_keeps_its_own_copy() {
    let Setup {
        core,
        song,
        entry,
        dir,
        _cache,
        _config,
    } = setup().await;
    core.dispatch(SetDefaults {
        update_service_on_edit: Some(false),
        ..Default::default()
    })
    .await
    .unwrap();
    let events = edit(&core, &song, "Changed words").await;
    // The service changed: it holds a copy now.
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::LibraryItemChanged { .. }))
    );
    let (texts, _) = live_texts(&core).await;
    assert_eq!(texts[1], "How sweet the sound", "Live keeps what it shows");
    core.dispatch(GoToEntry {
        entry: entry.clone(),
    })
    .await
    .unwrap();
    assert_eq!(live_texts(&core).await.0[1], "How sweet the sound");
    // The copy is saved with the service.
    let file = dir.0.join("Sunday.opal-service");
    core.dispatch(opal_api::SaveServiceAs {
        path: file.to_string_lossy().into_owned(),
        without_media: false,
    })
    .await
    .unwrap();
    let saved = service_in(&file);
    let kept = &saved["content"]["entries"][0];
    assert_eq!(kept["useSnapshot"], json!(true));
    assert_eq!(
        kept["snapshot"]["content"]["sections"][0]["slides"][1][0],
        json!("How sweet the sound")
    );
    // A second edit keeps the first copy.
    edit(&core, &song, "Changed again").await;
    core.dispatch(GoToEntry {
        entry: entry.clone(),
    })
    .await
    .unwrap();
    assert_eq!(live_texts(&core).await.0[1], "How sweet the sound");

    // Turned back on, the next save brings the service up to date.
    core.dispatch(SetDefaults {
        update_service_on_edit: Some(true),
        ..Default::default()
    })
    .await
    .unwrap();
    edit(&core, &song, "Back in step").await;
    assert_eq!(live_texts(&core).await.0[1], "Back in step");
    core.dispatch(GoToEntry { entry }).await.unwrap();
    assert_eq!(live_texts(&core).await.0[1], "Back in step");
}

#[tokio::test]
async fn songs_export_as_openlyrics() {
    let Setup {
        core,
        song,
        dir,
        _cache,
        _config,
        ..
    } = setup().await;
    let out = dir.0.join("export");
    std::fs::create_dir_all(&out).unwrap();
    // One song to a file.
    let file = out.join("grace.xml");
    core.dispatch(ExportOpenLyrics {
        items: vec![song.clone()],
        path: file.to_string_lossy().into_owned(),
    })
    .await
    .unwrap();
    let xml = std::fs::read_to_string(&file).unwrap();
    assert!(xml.contains("<title original=\"true\">Amazing Grace</title>"));
    assert!(xml.contains("<ccliNo>22025</ccliNo>"));
    // Every song to a folder, twice: the second doesn't write over the
    // first.
    for _ in 0..2 {
        core.dispatch(ExportOpenLyrics {
            items: Vec::new(),
            path: out.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    }
    assert!(out.join("Amazing Grace (John Newton).xml").exists());
    assert!(out.join("Amazing Grace (John Newton)-2.xml").exists());
    // Several items need a folder.
    let error = core
        .dispatch(ExportOpenLyrics {
            items: vec![song.clone(), song],
            path: file.to_string_lossy().into_owned(),
        })
        .await
        .unwrap_err();
    assert!(matches!(error, opal_api::ApiError::InvalidArguments { .. }));
}

#[tokio::test]
async fn a_song_is_read_from_a_file_without_adding_it() {
    let Setup {
        core,
        song,
        dir,
        _cache,
        _config,
        ..
    } = setup().await;
    // An OpenLyrics file, as exported.
    let file = dir.0.join("song.xml");
    core.dispatch(ExportOpenLyrics {
        items: vec![song.clone()],
        path: file.to_string_lossy().into_owned(),
    })
    .await
    .unwrap();
    let read = core
        .ask(opal_api::ReadItemFile {
            path: file.to_string_lossy().into_owned(),
            item_kind: "song".into(),
        })
        .await
        .unwrap();
    assert_eq!(read.item["title"], "Amazing Grace");
    assert_eq!(read.item["kind"], "song");
    assert_ne!(read.item["id"], Value::from(song.clone()), "a new id");
    assert_eq!(read.item["content"]["sections"][1]["type"], "chorus");

    // The library has the one song still.
    let search = core
        .ask(opal_api::Search {
            query: String::new(),
            kinds: vec!["song".into()],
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
    assert_eq!(search.hits.len(), 1);

    // An Opal item file.
    let details = core.ask(GetItem { id: song.clone() }).await.unwrap();
    let opal = dir.0.join("song.opal");
    std::fs::write(&opal, serde_json::to_vec(&details.item).unwrap()).unwrap();
    let read = core
        .ask(opal_api::ReadItemFile {
            path: opal.to_string_lossy().into_owned(),
            item_kind: "song".into(),
        })
        .await
        .unwrap();
    assert_eq!(read.item["title"], "Amazing Grace");
    assert_ne!(read.item["id"], Value::from(song));

    // Asking for a theme from a song's file finds nothing.
    assert!(
        core.ask(opal_api::ReadItemFile {
            path: file.to_string_lossy().into_owned(),
            item_kind: "theme".into(),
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

#[tokio::test]
async fn a_service_keeps_its_arrangement_when_the_library_changes_it() {
    let Setup {
        core,
        song,
        dir,
        _cache,
        _config,
        ..
    } = setup().await;
    // The song gains a short arrangement, and the service uses it.
    let mut item = core.ask(GetItem { id: song.clone() }).await.unwrap().item;
    item["content"]["variations"] = json!([
        {"id": "full", "name": "Full", "order": ["v1", "c"]},
        {"id": "short", "name": "Short", "order": ["c"]}
    ]);
    core.dispatch(SaveItem { item }).await.unwrap();
    core.dispatch(AddToService {
        item: song.clone(),
        variation: Some("short".into()),
        at: None,
        others: Vec::new(),
    })
    .await
    .unwrap();
    let file = dir.0.join("Sunday.opal-service");
    let save = || async {
        core.dispatch(opal_api::SaveServiceAs {
            path: file.to_string_lossy().into_owned(),
            without_media: false,
        })
        .await
        .unwrap();
        service_in(&file)["content"]["entries"][1].clone()
    };

    // New words follow: the arrangement is the same.
    edit(&core, &song, "New words").await;
    assert_eq!(save().await["useSnapshot"], json!(null));

    // The arrangement changing in the library leaves the service as planned.
    let mut item = core.ask(GetItem { id: song.clone() }).await.unwrap().item;
    item["content"]["variations"][1]["order"] = json!(["c", "v1", "c"]);
    core.dispatch(SaveItem { item }).await.unwrap();
    let entry = save().await;
    assert_eq!(entry["useSnapshot"], json!(true));
    assert_eq!(
        entry["snapshot"]["content"]["variations"][1]["order"],
        json!(["c"])
    );

    // Put back as it was, the service follows the library again.
    let mut item = core.ask(GetItem { id: song.clone() }).await.unwrap().item;
    item["content"]["variations"][1]["order"] = json!(["c"]);
    core.dispatch(SaveItem { item }).await.unwrap();
    assert_eq!(save().await["useSnapshot"], json!(null));

    // An arrangement removed keeps the service's copy too.
    let mut item = core.ask(GetItem { id: song.clone() }).await.unwrap().item;
    item["content"]["variations"] = json!([{"id": "full", "name": "Full", "order": ["v1", "c"]}]);
    core.dispatch(SaveItem { item }).await.unwrap();
    assert_eq!(save().await["useSnapshot"], json!(true));
}
