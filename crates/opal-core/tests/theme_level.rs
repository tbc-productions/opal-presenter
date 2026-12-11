//! The theme level, through the core: whose theme wins at item, service
//! and global level, with the Bible theme kept for passages and an
//! entry's own theme kept at every level; and Preview and Live shown again
//! with the new themes when the level changes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddPassageToService, AddToService, CreateLibrary, Event, GetEntryTheme, GetItemTheme,
    GetLiveState, GetServiceState, GetSettings, GoToEntry, GoToSlide, ImportBible, NewService,
    PreviewEntry, SaveItem, SetBibleTheme, SetDefaultTheme, SetServiceEntry, SetServiceTheme,
    SetThemeLevel, ThemeLevel,
};
use opal_core::{CoreBuilder, CoreHandle};
use opal_model::theme::ThemeSource;
use serde_json::{Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-theme-level-{name}-{}-{}",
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

/// A copy of the Opal Light theme, titled `title`, with an id of its own.
fn theme(title: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schemas/examples/opal-light.opal");
    let mut theme: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let object = theme.as_object_mut().unwrap();
    object.remove("id");
    object.insert("title".into(), json!(title));
    theme
}

/// The live item's theme: its title and which rule chose it.
fn live_theme(core: &CoreHandle) -> (String, ThemeSource) {
    let shown = core
        .live_item()
        .borrow()
        .clone()
        .expect("something is live");
    let theme = shown.theme.as_ref().expect("a theme");
    (theme.item.title.clone(), theme.source)
}

fn preview_theme(core: &CoreHandle) -> (String, ThemeSource) {
    let shown = core
        .preview_item()
        .borrow()
        .clone()
        .expect("something is in Preview");
    let theme = shown.theme.as_ref().expect("a theme");
    (theme.item.title.clone(), theme.source)
}

async fn set_level(core: &CoreHandle, level: ThemeLevel) -> Vec<Event> {
    core.dispatch(SetThemeLevel { level }).await.unwrap().events
}

#[tokio::test]
#[allow(clippy::too_many_lines, reason = "one service, shown at each level")]
async fn each_theme_level_picks_whose_theme_shows() {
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
    let save = |item: Value| {
        let core = core.clone();
        async move { added_id(&core.dispatch(SaveItem { item }).await.unwrap().events) }
    };
    let default = save(theme("Default theme")).await;
    let bible = save(theme("Bible theme")).await;
    let service = save(theme("Service theme")).await;
    let service_bible = save(theme("Service Bible theme")).await;
    let own = save(theme("Song’s own theme")).await;
    let chosen = save(theme("Entry theme")).await;
    let song = save(json!({
        "kind": "song",
        "title": "Amazing Grace",
        "theme": {"ref": own},
        "content": {"sections": [{"id": "v1", "type": "verse", "slides": [["Amazing grace"], ["How sweet the sound"]]}]}
    }))
    .await;
    let zefania = dir.0.join("sample.xml");
    std::fs::write(
        &zefania,
        r#"<XMLBIBLE biblename="Sample">
          <INFORMATION><title>Sample Bible</title><identifier>SMP</identifier><rights>Public domain</rights></INFORMATION>
          <BIBLEBOOK bnumber="43"><CHAPTER cnumber="3">
            <VERS vnumber="16">First words.</VERS><VERS vnumber="17">Second words.</VERS>
          </CHAPTER></BIBLEBOOK>
        </XMLBIBLE>"#,
    )
    .unwrap();
    core.dispatch(ImportBible {
        paths: vec![zefania.to_string_lossy().into_owned()],
        ..Default::default()
    })
    .await
    .unwrap();
    core.dispatch(SetDefaultTheme {
        theme: Some(default.clone()),
    })
    .await
    .unwrap();
    core.dispatch(SetBibleTheme {
        theme: Some(bible.clone()),
    })
    .await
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
    core.dispatch(AddPassageToService {
        bible: "smp".into(),
        reference: "John 3:16-17".into(),
        second_bible: None,
        verse_layout: Some(opal_api::VerseLayout::VersePerSlide),
        at: None,
    })
    .await
    .unwrap();
    for (theme, bible) in [(&service, false), (&service_bible, true)] {
        core.dispatch(SetServiceTheme {
            theme: Some(theme.clone()),
            bible,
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
        .entries;
    let (song_entry, passage_entry) = (entries[0].id.clone(), entries[1].id.clone());
    let shown = |entry: &str| {
        let core = core.clone();
        let entry = entry.to_owned();
        async move {
            core.dispatch(GoToEntry {
                entry: entry.clone(),
            })
            .await
            .unwrap();
            let live = live_theme(&core);
            // `service.entry_theme` says the same.
            let asked = core.ask(GetEntryTheme { entry }).await.unwrap();
            assert_eq!(asked.title.as_deref(), Some(live.0.as_str()));
            assert_eq!(asked.source, live.1.as_str());
            live
        }
    };

    // Item level, as before: the song's own theme; the passage, the
    // service's Bible theme.
    assert_eq!(
        core.ask(GetSettings {}).await.unwrap().theme_level,
        ThemeLevel::Item
    );
    assert_eq!(
        shown(&song_entry).await,
        ("Song’s own theme".into(), ThemeSource::Item)
    );
    assert_eq!(
        shown(&passage_entry).await,
        ("Service Bible theme".into(), ThemeSource::ServiceBible)
    );

    // Service level: the service's theme over the song's own.
    let events = set_level(&core, ThemeLevel::Service).await;
    assert!(events.contains(&Event::ThemeLevelChanged {
        level: ThemeLevel::Service
    }));
    assert_eq!(
        shown(&song_entry).await,
        ("Service theme".into(), ThemeSource::Service)
    );
    assert_eq!(
        shown(&passage_entry).await,
        ("Service Bible theme".into(), ThemeSource::ServiceBible)
    );

    // Global level: the default over everything, but passages keep the
    // library's Bible theme.
    set_level(&core, ThemeLevel::Global).await;
    assert_eq!(
        shown(&song_entry).await,
        ("Default theme".into(), ThemeSource::Default)
    );
    assert_eq!(
        shown(&passage_entry).await,
        ("Bible theme".into(), ThemeSource::DefaultBible)
    );
    let asked = core
        .ask(GetEntryTheme {
            entry: song_entry.clone(),
        })
        .await
        .unwrap();
    assert_eq!(asked.level, ThemeLevel::Global);
    // The editor's question about the song on its own says the same.
    let alone = core
        .ask(GetItemTheme {
            id: song.clone(),
            unsaved: false,
            theme: None,
        })
        .await
        .unwrap();
    assert_eq!(
        (alone.title.as_deref(), alone.source.as_str(), alone.level),
        (Some("Default theme"), "default", ThemeLevel::Global)
    );
    // Setting the level it already has changes nothing.
    assert_eq!(set_level(&core, ThemeLevel::Global).await, []);

    // An entry's own theme wins at every level.
    core.dispatch(SetServiceEntry {
        entry: song_entry.clone(),
        notes: None,
        length: None,
        variation: None,
        title: None,
        advance: None,
        looped: None,
        theme: Some(chosen.clone()),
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
    for level in [ThemeLevel::Global, ThemeLevel::Service, ThemeLevel::Item] {
        set_level(&core, level).await;
        assert_eq!(
            shown(&song_entry).await,
            ("Entry theme".into(), ThemeSource::Entry),
            "{level:?}"
        );
    }

    // The level is kept on this computer.
    let settings = std::fs::read_to_string(config.0.join("settings.json")).unwrap();
    assert!(!settings.contains("theme_level"), "item level is left out");
    set_level(&core, ThemeLevel::Service).await;
    let settings = std::fs::read_to_string(config.0.join("settings.json")).unwrap();
    assert!(
        settings.contains(r#""theme_level": "service""#),
        "{settings}"
    );
}

#[allow(clippy::too_many_lines, reason = "one story, step by step")]
#[tokio::test]
async fn preview_and_live_change_theme_with_the_level_at_once() {
    let dir = TempDir::new("retheme");
    let cache = TempDir::new("retheme-cache");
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
    let default = save(theme("Default theme")).await;
    let own = save(theme("Song’s own theme")).await;
    let song = |title: &str| {
        json!({
            "kind": "song",
            "title": title,
            "theme": {"ref": own},
            "content": {"sections": [{"id": "v1", "type": "verse", "slides": [["One"], ["Two"]]}]}
        })
    };
    let first = save(song("First")).await;
    let second = save(song("Second")).await;
    core.dispatch(SetDefaultTheme {
        theme: Some(default),
    })
    .await
    .unwrap();
    core.dispatch(NewService {
        title: None,
        date: None,
    })
    .await
    .unwrap();
    for item in [&first, &second] {
        core.dispatch(AddToService {
            item: item.clone(),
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
        .entries;
    core.dispatch(GoToEntry {
        entry: entries[0].id.clone(),
    })
    .await
    .unwrap();
    core.dispatch(GoToSlide { index: 1 }).await.unwrap();
    core.dispatch(PreviewEntry {
        entry: entries[1].id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(live_theme(&core).0, "Song’s own theme");
    assert_eq!(preview_theme(&core).0, "Song’s own theme");

    let mut events = core.subscribe();
    set_level(&core, ThemeLevel::Global).await;
    assert_eq!(
        live_theme(&core),
        ("Default theme".into(), ThemeSource::Default)
    );
    assert_eq!(
        preview_theme(&core),
        ("Default theme".into(), ThemeSource::Default)
    );
    // Live stays on the same slide, says what it shows, and tells the
    // outputs and Preview to draw again.
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.index, Some(1));
    assert_eq!(live.item.unwrap().theme.as_deref(), Some("Default theme"));
    let mut seen = Vec::new();
    while let Ok(record) = events.try_recv() {
        seen.push(record.event);
    }
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::LiveSlideChanged { index: Some(1), .. })),
        "{seen:?}"
    );
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::PreviewChanged { .. })),
        "{seen:?}"
    );

    // And back.
    set_level(&core, ThemeLevel::Item).await;
    assert_eq!(
        live_theme(&core),
        ("Song’s own theme".into(), ThemeSource::Item)
    );
}
