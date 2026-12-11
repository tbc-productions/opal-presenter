//! Managing themes through the core: new themes from starters, renaming,
//! where a theme is used, the default theme reaching Live at once, and a
//! theme chosen for Preview or Live. Also songs' cover slides and the
//! computer's footer template.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddToService, ApiError, CreateLibrary, DeleteItem, DuplicateItem, Event, GetItem, GetLiveState,
    GetServiceState, GetThemeUsage, GoToEntry, GoToSlide, NewService, NewTheme, RenameItem,
    SaveItem, SetBibleTheme, SetDefaultTheme, SetDefaults, SetLiveTheme, SetServiceTheme,
};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::json;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-themes-{name}-{}-{}",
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
    _dirs: [TempDir; 3],
}

fn added(events: &[Event]) -> String {
    events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("an item was added")
}

/// A library with one song, live from a service on its second slide.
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
    let song = added(
        &core
            .dispatch(SaveItem {
                item: json!({
                    "kind": "song",
                    "title": "Amazing Grace",
                    "core": {"authors": [{"name": "John Newton", "role": "words"}],
                             "copyright": "Public domain", "ccli": "22025"},
                    "content": {"sections": [
                        {"id": "v1", "type": "verse", "slides": [["Amazing grace"], ["How sweet the sound"]]}
                    ]}
                }),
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
    core.dispatch(GoToEntry { entry }).await.unwrap();
    core.dispatch(GoToSlide { index: 1 }).await.unwrap();
    Setup {
        core,
        song,
        _dirs: [dir, cache, config],
    }
}

/// The title of the theme Live shows its item with.
fn live_theme(core: &CoreHandle) -> Option<String> {
    core.live_item()
        .borrow()
        .as_ref()
        .and_then(|item| item.theme.as_ref().map(|d| d.item.title.clone()))
}

#[tokio::test]
async fn themes_are_made_renamed_and_their_users_found() {
    let Setup { core, song, _dirs } = setup().await;
    // From a starter, by title in any case: the copy is the library's own.
    let evening = added(
        &core
            .dispatch(NewTheme {
                title: "Evening copy".into(),
                starter: Some("evening".into()),
            })
            .await
            .unwrap()
            .events,
    );
    let item = core
        .ask(GetItem {
            id: evening.clone(),
        })
        .await
        .unwrap()
        .item;
    assert_eq!(item["kind"], "theme");
    assert_eq!(item["content"]["background"], "background");
    assert!(item["metadata"].get("opal:starter").is_none());
    // A plain one, and an unknown starter is refused with the choices.
    let plain = added(
        &core
            .dispatch(NewTheme {
                title: "Plain".into(),
                starter: None,
            })
            .await
            .unwrap()
            .events,
    );
    let error = core
        .dispatch(NewTheme {
            title: "Nope".into(),
            starter: Some("Sunset".into()),
        })
        .await
        .unwrap_err();
    assert!(error.to_string().contains("Paper"), "{error}");

    // Renaming keeps the id and everything else.
    core.dispatch(RenameItem {
        id: plain.clone(),
        title: "  Plain words  ".into(),
    })
    .await
    .unwrap();
    let item = core.ask(GetItem { id: plain.clone() }).await.unwrap().item;
    assert_eq!(item["title"], "Plain words");
    assert!(
        core.dispatch(RenameItem {
            id: plain.clone(),
            title: " ".into(),
        })
        .await
        .is_err()
    );

    // Nothing uses it yet.
    let usage = core.ask(GetThemeUsage { id: plain.clone() }).await.unwrap();
    assert!(!usage.default && !usage.bible && usage.users.is_empty());
    // The song and the service choose it; and it becomes the default.
    let mut item = core.ask(GetItem { id: song.clone() }).await.unwrap().item;
    item["theme"] = json!({"ref": plain});
    core.dispatch(SaveItem { item }).await.unwrap();
    core.dispatch(SetServiceTheme {
        theme: Some(plain.clone()),
        bible: false,
    })
    .await
    .unwrap();
    core.dispatch(SetDefaultTheme {
        theme: Some(plain.clone()),
    })
    .await
    .unwrap();
    let usage = core.ask(GetThemeUsage { id: plain.clone() }).await.unwrap();
    assert!(usage.default && !usage.bible);
    let titles: Vec<&str> = usage.users.iter().map(|u| u.title.as_str()).collect();
    // Services are files of their own, not library items.
    assert_eq!(titles, ["Amazing Grace"]);
}

#[tokio::test]
async fn a_new_default_and_a_chosen_theme_show_live_at_once() {
    let Setup { core, _dirs, .. } = setup().await;
    let first = added(
        &core
            .dispatch(NewTheme {
                title: "First".into(),
                starter: Some("Paper".into()),
            })
            .await
            .unwrap()
            .events,
    );
    let second = added(
        &core
            .dispatch(NewTheme {
                title: "Second".into(),
                starter: Some("Flow".into()),
            })
            .await
            .unwrap()
            .events,
    );
    core.dispatch(SetDefaultTheme {
        theme: Some(first.clone()),
    })
    .await
    .unwrap();
    assert_eq!(live_theme(&core).as_deref(), Some("First"));
    // Chosen for Live, on the same slide, until the rule is asked for again.
    core.dispatch(SetLiveTheme {
        theme: Some(second.clone()),
    })
    .await
    .unwrap();
    assert_eq!(live_theme(&core).as_deref(), Some("Second"));
    assert_eq!(core.ask(GetLiveState {}).await.unwrap().index, Some(1));
    core.dispatch(SetLiveTheme { theme: None }).await.unwrap();
    assert_eq!(live_theme(&core).as_deref(), Some("First"));
    // Only themes.
    let song = core
        .live_item()
        .borrow()
        .as_ref()
        .unwrap()
        .item
        .id
        .to_string();
    assert!(
        core.dispatch(SetLiveTheme { theme: Some(song) })
            .await
            .is_err()
    );
    // A duplicate of a starter is the library's own.
    core.dispatch(opal_api::AddStarterThemes {}).await.unwrap();
    let starter = opal_model::theme::default_starter().id.to_string();
    let copy = added(
        &core
            .dispatch(DuplicateItem {
                id: starter,
                title: None,
            })
            .await
            .unwrap()
            .events,
    );
    let item = core.ask(GetItem { id: copy }).await.unwrap().item;
    assert!(item["metadata"].get("opal:starter").is_none());
}

#[tokio::test]
async fn songs_get_a_cover_slide_and_the_footer_template() {
    let Setup { core, song, _dirs } = setup().await;
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides.len(), 2);
    core.dispatch(SetDefaults {
        song_cover: Some(true),
        song_footer: Some("{title}\r\n{ccli}\n\n".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    // The cover comes first, and Live stays on the same words.
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides.len(), 3);
    assert_eq!(live.slides[0], "Amazing Grace\nJohn Newton\nPublic domain");
    assert_eq!(live.index, Some(2));
    let sections = live.item.unwrap().sections;
    assert_eq!(sections[0].id, opal_model::cover::SECTION);
    assert_eq!(sections[0].key, "T");
    let shown = core.live_item().borrow().clone().unwrap();
    assert_eq!(shown.footer.as_deref(), Some("{title}\n{ccli}"));

    // A song can say no for itself.
    let mut item = core.ask(GetItem { id: song.clone() }).await.unwrap().item;
    item["content"]["cover"] = json!(false);
    core.dispatch(SaveItem { item }).await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(live.slides.len(), 2);
    assert_eq!(live.index, Some(1));

    // Blank is Opal's standard footer.
    core.dispatch(SetDefaults {
        song_footer: Some("  \n".into()),
        ..Default::default()
    })
    .await
    .unwrap();
    let shown = core.live_item().borrow().clone().unwrap();
    assert_eq!(shown.footer, None);
}

/// Changing what a theme is for (and copying it) keeps it, and its copies,
/// in the Themes tab's search.
#[tokio::test]
async fn a_theme_stays_listed_when_what_it_is_for_changes() {
    let dir = TempDir::new("watched");
    let cache = TempDir::new("watched-cache");
    let config = TempDir::new("watched-config");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(true, std::time::Duration::from_millis(50))
        .settings_file(config.0.join("settings.json"))
        .spawn();
    core.dispatch(CreateLibrary {
        path: dir.0.join("Library").to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    // Searched again and again while the library notices its own writes.
    let settle = || {
        let core = core.clone();
        async move {
            for _ in 0..40 {
                let found = core
                    .ask(opal_api::Search {
                        kinds: vec!["theme".into()],
                        ..Default::default()
                    })
                    .await
                    .unwrap();
                assert_eq!(found.hits.len(), 2, "both themes listed");
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }
    };
    let themes = |core: &CoreHandle| {
        let core = core.clone();
        async move {
            let found = core
                .ask(opal_api::Search {
                    kinds: vec!["theme".into(), "style".into()],
                    ..Default::default()
                })
                .await
                .unwrap();
            let mut titles: Vec<String> = found.hits.into_iter().map(|h| h.item.title).collect();
            titles.sort();
            titles
        }
    };
    let theme = added(
        &core
            .dispatch(NewTheme {
                title: "Dark".into(),
                starter: None,
            })
            .await
            .unwrap()
            .events,
    );
    let copy = added(
        &core
            .dispatch(DuplicateItem {
                id: theme.clone(),
                title: Some("Dark – Copy".into()),
            })
            .await
            .unwrap()
            .events,
    );
    settle().await;
    assert_eq!(themes(&core).await, ["Dark", "Dark – Copy"]);
    for (id, songs) in [
        (&copy, true),
        (&theme, false),
        (&copy, false),
        (&theme, true),
    ] {
        let theme = Some(id.clone());
        if songs {
            core.dispatch(SetDefaultTheme { theme }).await.unwrap();
        } else {
            core.dispatch(opal_api::SetBibleTheme { theme })
                .await
                .unwrap();
        }
        settle().await;
        assert_eq!(themes(&core).await, ["Dark", "Dark – Copy"]);
    }
    for (id, use_for) in [(&theme, "songs"), (&copy, "bible"), (&theme, "all")] {
        let mut item = core.ask(GetItem { id: id.clone() }).await.unwrap().item;
        item["content"]["for"] = json!(use_for);
        core.dispatch(SaveItem { item }).await.unwrap();
        settle().await;
        assert_eq!(
            themes(&core).await,
            ["Dark", "Dark – Copy"],
            "for {use_for}"
        );
    }
}

/// Deleting a default theme says which theme it is and what it is the
/// default for; another theme deletes.
#[tokio::test]
async fn a_default_theme_says_which_default_it_is() {
    let Setup { core, _dirs, .. } = setup().await;
    let new = |title: &str| {
        let core = core.clone();
        let title = title.to_owned();
        async move {
            added(
                &core
                    .dispatch(NewTheme {
                        title,
                        starter: None,
                    })
                    .await
                    .unwrap()
                    .events,
            )
        }
    };
    let evening = new("Evening").await;
    let scripture = new("Scripture").await;
    let spare = new("Spare").await;
    core.dispatch(SetDefaultTheme {
        theme: Some(evening.clone()),
    })
    .await
    .unwrap();
    core.dispatch(SetBibleTheme {
        theme: Some(scripture.clone()),
    })
    .await
    .unwrap();
    let delete = |id: &str| {
        core.dispatch(DeleteItem {
            id: id.to_owned(),
            others: Vec::new(),
        })
    };
    assert_eq!(
        delete(&evening).await.unwrap_err(),
        ApiError::ThemeIsDefault {
            title: "Evening".into(),
            default_for: "songs".into(),
        }
    );
    assert_eq!(
        delete(&scripture).await.unwrap_err(),
        ApiError::ThemeIsDefault {
            title: "Scripture".into(),
            default_for: "bible".into(),
        }
    );
    delete(&spare).await.unwrap();
}
