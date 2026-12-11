//! What shows as it is, without a theme (pictures here; presentations made
//! in other apps, videos, sound, web pages and live feeds alike): no theme
//! can be chosen for it, and it can't be blanked to one. Blanked to the
//! theme when it goes live, the outputs show the logo, or black.

use std::path::PathBuf;

use opal_api::{
    AddMedia, AddToService, ApiError, Blank, BlankMode, BlankToBackground, CreateLibrary, Event,
    GetLiveState, GoToEntry, NewService, NewTheme, PreviewEntry, SaveItem, SetLiveTheme, SetLogo,
    SetPreviewTheme, SetServiceEntry,
};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::json;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "opal-no-theme-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |t| t.as_nanos())
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A core with a library, a theme, and a service of a song and a picture.
struct Setup {
    core: CoreHandle,
    song: String,
    picture: String,
    theme: String,
    dir: TempDir,
    _cache: TempDir,
}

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
        let song = json!({
            "kind": "song",
            "title": "Paper Boats",
            "content": {"sections": [{"id": "v1", "type": "verse",
                "slides": [["Paper boats along the river"], ["Carry lanterns home"]]}]}
        });
        let song = added(&core.dispatch(SaveItem { item: song }).await.unwrap());
        let file = dir.0.join("harbour.png");
        std::fs::write(&file, b"\x89PNG\r\n\x1a\n a stand-in").unwrap();
        let picture = added(
            &core
                .dispatch(AddMedia {
                    paths: vec![file.to_string_lossy().into_owned()],
                })
                .await
                .unwrap(),
        );
        let theme = added(
            &core
                .dispatch(NewTheme {
                    title: "Evening".into(),
                    starter: None,
                })
                .await
                .unwrap(),
        );
        for item in [&song, &picture] {
            core.dispatch(AddToService {
                item: item.clone(),
                variation: None,
                at: None,
                others: Vec::new(),
            })
            .await
            .unwrap();
        }
        let entries: Vec<String> = core
            .ask(opal_api::GetServiceState {})
            .await
            .unwrap()
            .service
            .unwrap()
            .entries
            .into_iter()
            .map(|e| e.id)
            .collect();
        Self {
            core,
            song: entries[0].clone(),
            picture: entries[1].clone(),
            theme,
            dir,
            _cache: cache,
        }
    }

    async fn go(&self, entry: &str) -> opal_api::Receipt {
        self.core
            .dispatch(GoToEntry {
                entry: entry.to_owned(),
            })
            .await
            .unwrap()
    }

    async fn blank(&self) -> Option<BlankMode> {
        self.core.ask(GetLiveState {}).await.unwrap().blank
    }
}

/// The blanks a receipt's events announce.
fn blanked(receipt: &opal_api::Receipt) -> Vec<Option<BlankMode>> {
    receipt
        .events
        .iter()
        .filter_map(|event| match event {
            Event::BlankChanged { blank } => Some(*blank),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn no_theme_can_be_chosen_for_a_picture() {
    let setup = Setup::new("choose").await;
    let core = &setup.core;
    let entry = |entry: &str| SetServiceEntry {
        entry: entry.to_owned(),
        theme: Some(setup.theme.clone()),
        ..SetServiceEntry::default()
    };
    assert_eq!(
        core.dispatch(entry(&setup.picture)).await,
        Err(ApiError::ItemHasNoTheme {
            kind: "media".into()
        })
    );
    core.dispatch(entry(&setup.song)).await.unwrap();

    // Not for Preview or Live either; back to the usual theme is fine.
    core.dispatch(PreviewEntry {
        entry: setup.picture.clone(),
    })
    .await
    .unwrap();
    assert!(matches!(
        core.dispatch(SetPreviewTheme {
            theme: Some(setup.theme.clone())
        })
        .await,
        Err(ApiError::ItemHasNoTheme { .. })
    ));
    core.dispatch(SetPreviewTheme { theme: None })
        .await
        .unwrap();
    setup.go(&setup.picture).await;
    assert!(matches!(
        core.dispatch(SetLiveTheme {
            theme: Some(setup.theme.clone())
        })
        .await,
        Err(ApiError::ItemHasNoTheme { .. })
    ));
    setup.go(&setup.song).await;
    core.dispatch(SetLiveTheme {
        theme: Some(setup.theme.clone()),
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn blanking_to_the_theme_needs_a_theme_live() {
    let setup = Setup::new("refused").await;
    let core = &setup.core;
    // With nothing live, as ever.
    core.dispatch(BlankToBackground {}).await.unwrap();
    assert_eq!(setup.blank().await, Some(BlankMode::Background));
    core.dispatch(opal_api::Unblank {}).await.unwrap();

    setup.go(&setup.picture).await;
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert!(live.item.unwrap().without_theme);
    let refused = Err(ApiError::NoThemeToBlankTo {
        kind: "media".into(),
    });
    assert_eq!(core.dispatch(BlankToBackground {}).await, refused);
    assert_eq!(
        core.dispatch(Blank {
            mode: BlankMode::Background
        })
        .await,
        refused
    );
    assert_eq!(setup.blank().await, None);
    core.dispatch(Blank {
        mode: BlankMode::Black,
    })
    .await
    .unwrap();

    setup.go(&setup.song).await;
    assert!(
        !core
            .ask(GetLiveState {})
            .await
            .unwrap()
            .item
            .unwrap()
            .without_theme
    );
    core.dispatch(BlankToBackground {}).await.unwrap();
    assert_eq!(setup.blank().await, Some(BlankMode::Background));
}

#[tokio::test]
async fn going_live_without_a_theme_blanks_to_opals_logo_without_one() {
    let setup = Setup::new("opal-logo").await;
    setup.go(&setup.song).await;
    setup.core.dispatch(BlankToBackground {}).await.unwrap();
    let receipt = setup.go(&setup.picture).await;
    assert_eq!(blanked(&receipt), [Some(BlankMode::Logo)]);
    assert_eq!(setup.blank().await, Some(BlankMode::Logo));
    // A song after it doesn't go back to the theme by itself.
    let receipt = setup.go(&setup.song).await;
    assert_eq!(blanked(&receipt), []);
    assert_eq!(setup.blank().await, Some(BlankMode::Logo));
}

#[tokio::test]
async fn going_live_without_a_theme_blanks_to_the_logo() {
    let setup = Setup::new("logo").await;
    let logo = setup.dir.0.join("church.png");
    std::fs::write(&logo, b"\x89PNG\r\n\x1a\n a stand-in logo").unwrap();
    setup
        .core
        .dispatch(SetLogo {
            path: Some(logo.to_string_lossy().into_owned()),
            name: None,
        })
        .await
        .unwrap();
    setup.go(&setup.song).await;
    setup.core.dispatch(BlankToBackground {}).await.unwrap();
    let receipt = setup.go(&setup.picture).await;
    assert_eq!(blanked(&receipt), [Some(BlankMode::Logo)]);
    assert_eq!(setup.blank().await, Some(BlankMode::Logo));
    setup.go(&setup.song).await;
    assert_eq!(setup.blank().await, Some(BlankMode::Logo));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_theme_chosen_for_preview_goes_live_with_it() {
    let setup = Setup::new("preview-theme-live").await;
    let core = &setup.core;
    core.dispatch(PreviewEntry {
        entry: setup.song.clone(),
    })
    .await
    .unwrap();
    core.dispatch(SetPreviewTheme {
        theme: Some(setup.theme.clone()),
    })
    .await
    .unwrap();
    core.dispatch(opal_api::GoLive {}).await.unwrap();
    let live = core.ask(GetLiveState {}).await.unwrap();
    assert_eq!(
        live.item.and_then(|item| item.theme).as_deref(),
        Some("Evening"),
        "the theme dropped on Preview shows live"
    );
    // Only the item that went live takes it.
    core.dispatch(PreviewEntry {
        entry: setup.song.clone(),
    })
    .await
    .unwrap();
    let preview = core.ask(opal_api::GetPreviewState {}).await.unwrap();
    assert_ne!(
        preview.item.and_then(|item| item.theme).as_deref(),
        Some("Evening")
    );
}
