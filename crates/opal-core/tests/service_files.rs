//! Services as files: saved where the operator chooses, titled after the
//! file, opened again with what they need, arriving whole in another
//! library; and new services named from this computer's pattern.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddMedia, AddPassageToService, AddServiceHeading, AddToService, ApiError, CreateLibrary, Event,
    GetEntrySlides, GetItem, GetServiceState, GetSettings, ImportBible, ListBibles, NewService,
    OpenService, SaveItem, SaveService, SaveServiceAs, ServiceDay, SetDefaults, SetServiceDetails,
    SetServiceTheme,
};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::{Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-service-files-{name}-{}-{}",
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

/// A core with a new, empty library.
async fn core_with_library(name: &str) -> (CoreHandle, TempDir, TempDir) {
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
    (core, dir, cache)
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

/// The names of the entries in the zip file at `path`.
fn names_in(path: &std::path::Path) -> Vec<String> {
    let zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    zip.file_names()
        .filter_map(Result::ok)
        .map(std::borrow::Cow::into_owned)
        .collect()
}

/// The manifest of the service file at `path`.
fn manifest_of(path: &std::path::Path) -> Value {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("manifest.json").unwrap(), &mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn a_service_is_saved_as_a_file_and_opened_again() {
    let (core, dir, _cache) = core_with_library("save").await;
    let file = dir.0.join("Morning tea.opal-service");
    let path = file.to_string_lossy().into_owned();
    // Nothing open, nothing to save.
    assert!(matches!(
        core.dispatch(SaveServiceAs {
            path: path.clone(),
            without_media: false,
        })
        .await,
        Err(ApiError::NoService)
    ));
    core.dispatch(NewService {
        title: Some("Morning".into()),
        date: Some("2026-12-06".into()),
    })
    .await
    .unwrap();
    // A new, empty service has nothing to save.
    let state = core.ask(GetServiceState {}).await.unwrap();
    assert!(state.service.unwrap().saved);
    core.dispatch(AddServiceHeading {
        title: "Welcome".into(),
        at: None,
    })
    .await
    .unwrap();
    let state = || async { core.ask(GetServiceState {}).await.unwrap().service.unwrap() };
    // A new service has no file yet: Save needs Save As first.
    assert_eq!(state().await.file, None);
    assert!(matches!(
        core.dispatch(SaveService {}).await,
        Err(ApiError::InvalidArguments { .. })
    ));
    core.dispatch(SaveServiceAs {
        path: path.clone(),
        without_media: false,
    })
    .await
    .unwrap();
    let saved = state().await;
    assert!(saved.saved);
    assert_eq!(saved.file.as_deref(), Some(path.as_str()));
    assert_eq!(saved.title, "Morning tea", "named after its file");
    assert_eq!(manifest_of(&file)["format"], "opal-service");
    // The library keeps no services.
    assert!(!dir.0.join("Library/services").exists());
    assert!(matches!(
        core.dispatch(SaveItem {
            item: json!({"kind": "service", "title": "In the library", "content": {"entries": []}}),
        })
        .await,
        Err(ApiError::InvalidArguments { .. } | ApiError::Internal { .. })
    ));

    // Changed, then saved to the same file.
    core.dispatch(AddServiceHeading {
        title: "Sermon".into(),
        at: None,
    })
    .await
    .unwrap();
    assert!(!state().await.saved);
    core.dispatch(SaveService {}).await.unwrap();
    assert!(state().await.saved);
    // It is the last service and first among the recent ones.
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.last_service.as_deref(), Some(path.as_str()));
    assert_eq!(settings.recent_services, std::slice::from_ref(&path));

    // A title typed in Service properties stays through Save: only
    // Save As names the service after its file.
    core.dispatch(SetServiceDetails {
        title: Some("Carols by candlelight".into()),
        date: None,
        time: None,
    })
    .await
    .unwrap();
    core.dispatch(SaveService {}).await.unwrap();
    assert_eq!(state().await.title, "Carols by candlelight");

    // Another service, then this one again from its file.
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    core.dispatch(OpenService { path: path.clone() })
        .await
        .unwrap();
    let opened = state().await;
    assert_eq!(opened.title, "Carols by candlelight");
    assert_eq!(opened.entries.len(), 2);
    assert!(opened.saved);
    // A file that isn't a service says so.
    let other = dir.0.join("not-a-service.opal-service");
    std::fs::write(&other, b"hello").unwrap();
    assert!(matches!(
        core.dispatch(OpenService {
            path: other.to_string_lossy().into_owned(),
        })
        .await,
        Err(ApiError::FileError { .. })
    ));
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one story, from a service in one library to the same service in another"
)]
async fn a_service_file_arrives_whole_in_another_library() {
    let (core, dir, _cache) = core_with_library("file-source").await;
    let save = |item: Value| {
        let core = core.clone();
        async move { added_id(&core.dispatch(SaveItem { item }).await.unwrap().events) }
    };
    let grace = save(json!({
        "kind": "song",
        "title": "Amazing Grace",
        "content": {"sections": [{"id": "v1", "type": "verse", "slides": [["Amazing grace"]]}]}
    }))
    .await;
    let notices = save(json!({
        "kind": "slides",
        "title": "Notices",
        "content": {"sections": [{"id": "s1", "type": "other", "slides": [["Morning tea"]]}]},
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
    let looped = save(json!({
        "kind": "loop",
        "title": "Before the service",
        "content": {"items": [
            {"id": "i1", "item": notices, "title": "Notices"},
            {"id": "i2", "item": sunrise, "title": "Sunrise"}
        ]},
    }))
    .await;
    let light = example("opal-light.opal");
    let light_id = light["id"].as_str().unwrap().to_owned();
    core.dispatch(SaveItem { item: light }).await.unwrap();
    // Two translations, each with a verse the passage doesn't show.
    for (file, name, short, words) in [
        (
            "sample.xml",
            "Sample Bible",
            "SMP",
            ["First words.", "Second words.", "Third words."],
        ),
        (
            "other.xml",
            "Other Bible",
            "OTH",
            ["Premiers mots.", "Deuxièmes mots.", "Troisièmes mots."],
        ),
    ] {
        let bible = dir.0.join(file);
        std::fs::write(
            &bible,
            format!(
                r#"<XMLBIBLE biblename="{name}">
                  <INFORMATION><title>{name}</title><identifier>{short}</identifier><rights>Public domain</rights></INFORMATION>
                  <BIBLEBOOK bnumber="43" bname="John"><CHAPTER cnumber="3">
                    <VERS vnumber="16">{}</VERS>
                    <VERS vnumber="17">{}</VERS>
                    <VERS vnumber="18">{}</VERS>
                  </CHAPTER></BIBLEBOOK>
                </XMLBIBLE>"#,
                words[0], words[1], words[2]
            ),
        )
        .unwrap();
        core.dispatch(ImportBible {
            paths: vec![bible.to_string_lossy().into_owned()],
            ..Default::default()
        })
        .await
        .unwrap();
    }

    // A service with a song, a library loop of the notices and the
    // picture, a passage and its own theme.
    core.dispatch(NewService {
        title: Some("Sunday 6 December, morning".into()),
        date: Some("2026-12-06".into()),
    })
    .await
    .unwrap();
    for item in [&grace, &looped] {
        core.dispatch(AddToService {
            item: item.clone(),
            variation: None,
            at: None,
            others: Vec::new(),
        })
        .await
        .unwrap();
    }
    core.dispatch(AddPassageToService {
        bible: "smp".into(),
        reference: "John 3:16-17".into(),
        verse_layout: None,
        second_bible: Some("oth".into()),
        at: None,
    })
    .await
    .unwrap();
    core.dispatch(SetServiceTheme {
        theme: Some(light_id.clone()),
        bible: false,
    })
    .await
    .unwrap();

    let file = dir.0.join("Sunday.opal-service");
    core.dispatch(SaveServiceAs {
        path: file.to_string_lossy().into_owned(),
        without_media: false,
    })
    .await
    .unwrap();
    let names = names_in(&file);
    // The service, the song, the loop, the notices and the picture in it,
    // and the theme; the picture's file; never a whole Bible.
    assert_eq!(names.iter().filter(|n| n.starts_with("items/")).count(), 6);
    assert_eq!(names.iter().filter(|n| n.starts_with("assets/")).count(), 1);
    assert!(!names.iter().any(|n| n.starts_with("bibles/")), "{names:?}");
    assert_eq!(manifest_of(&file)["media"], true);
    // Without media, the picture's file stays behind.
    let bare = dir.0.join("Sunday without media.opal-service");
    core.dispatch(SaveServiceAs {
        path: bare.to_string_lossy().into_owned(),
        without_media: true,
    })
    .await
    .unwrap();
    assert!(!names_in(&bare).iter().any(|n| n.starts_with("assets/")));
    assert_eq!(manifest_of(&bare)["media"], false);

    // Another library, on another computer.
    let (other, other_dir, _other_cache) = core_with_library("file-destination").await;
    other
        .dispatch(OpenService {
            path: file.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    let arrived = other
        .ask(GetServiceState {})
        .await
        .unwrap()
        .service
        .unwrap();
    assert_eq!(arrived.title, "Sunday");
    assert_eq!(arrived.theme.as_deref(), Some(light_id.as_str()));
    let kinds: Vec<&str> = arrived.entries.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["item", "item", "passage"]);
    // What it needed came into that library, the loop's items too.
    for id in [&grace, &looped, &notices, &sunrise, &light_id] {
        other.ask(GetItem { id: id.clone() }).await.unwrap();
    }
    // The picture's file, beside its item in the folder for the month.
    let stored = files_under(&other_dir.0.join("Library/media"))
        .into_iter()
        .filter(|path| path.extension().is_none_or(|e| e != "opal"))
        .count();
    assert_eq!(stored, 1);
    // Nothing is added to that library's Bibles: the passage carries its
    // verses.
    let bibles = other.ask(ListBibles {}).await.unwrap().bibles;
    assert!(
        !bibles
            .iter()
            .any(|b| b.name == "Sample Bible" || b.name == "Other Bible"),
        "{bibles:?}"
    );
    let slides = other
        .ask(GetEntrySlides {
            entry: arrived.entries[2].id.clone(),
        })
        .await
        .unwrap();
    assert!(
        slides
            .slides
            .iter()
            .any(|slide| slide.contains("First words")),
        "{:?}",
        slides.slides
    );
    assert!(
        !slides
            .slides
            .iter()
            .any(|slide| slide.contains("Third words")),
        "{:?}",
        slides.slides
    );
    other
        .dispatch(opal_api::GoToEntry {
            entry: arrived.entries[2].id.clone(),
        })
        .await
        .unwrap();
    let live = other.ask(opal_api::GetLiveState {}).await.unwrap();
    assert!(
        live.slides.iter().any(|s| s.contains("Premiers mots")),
        "{:?}",
        live.slides
    );
    // The loop goes round there too.
    other
        .dispatch(opal_api::GoToEntry {
            entry: arrived.entries[1].id.clone(),
        })
        .await
        .unwrap();
    let live = other.ask(opal_api::GetLiveState {}).await.unwrap();
    assert_eq!(live.slides, ["Morning tea", "Sunrise"]);

    // Opened again, it adds nothing more, and keeps that library's own
    // copies as they are.
    let receipt = other
        .dispatch(OpenService {
            path: file.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
    assert!(
        !receipt
            .events
            .iter()
            .any(|e| matches!(e, Event::LibraryItemAdded { .. })),
        "{:?}",
        receipt.events
    );
}

fn naming(pattern: &str, day: ServiceDay, time: &str) -> SetDefaults {
    SetDefaults {
        service_name: Some(pattern.into()),
        service_day: Some(day),
        service_time: Some(time.into()),
        item_transition: None,
        item_transition_seconds: None,
        item_transition_direction: None,
        ..Default::default()
    }
}

#[tokio::test]
async fn new_services_are_named_and_dated_by_the_pattern() {
    let (core, _dir, _cache) = core_with_library("naming").await;
    // The standard name: the next Sunday morning.
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    let date: jiff::civil::Date = state.date.as_deref().unwrap().parse().unwrap();
    assert_eq!(date.weekday(), jiff::civil::Weekday::Sunday);
    assert_eq!(state.time.as_deref(), Some("09:00"));
    assert!(state.title.starts_with("Sunday "), "{}", state.title);
    assert!(state.title.ends_with(" 9:00 am"), "{}", state.title);

    // Youth group on Friday nights.
    core.dispatch(naming(
        "Youth {weekday} {time}",
        ServiceDay::Friday,
        "19:30",
    ))
    .await
    .unwrap();
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert_eq!(state.title, "Youth Friday 7:30 pm");
    assert_eq!(state.time.as_deref(), Some("19:30"));
    let date: jiff::civil::Date = state.date.as_deref().unwrap().parse().unwrap();
    assert_eq!(date.weekday(), jiff::civil::Weekday::Friday);

    // A title or date given wins.
    core.dispatch(NewService {
        title: Some("Carols".into()),
        date: Some("2026-12-24".into()),
    })
    .await
    .unwrap();
    let state = core.ask(GetServiceState {}).await.unwrap().service.unwrap();
    assert_eq!(state.title, "Carols");
    assert_eq!(
        (state.date.as_deref(), state.time.as_deref()),
        (Some("2026-12-24"), None)
    );

    // A time that isn't one is refused; an empty pattern is the standard.
    assert!(matches!(
        core.dispatch(naming("{date}", ServiceDay::Sunday, "half past nine"))
            .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    let receipt = core
        .dispatch(naming(" ", ServiceDay::Sunday, "9:5"))
        .await
        .unwrap();
    assert!(receipt.events.iter().any(|event| matches!(
        event,
        Event::DefaultsChanged { defaults }
            if defaults.service_name == opal_api::DEFAULT_SERVICE_NAME
                && defaults.service_time == "09:05"
    )));
}

/// Every file under `dir`.
fn files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.push(path);
        }
    }
    found
}
