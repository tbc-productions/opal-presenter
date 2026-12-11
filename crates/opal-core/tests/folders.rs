//! Folders, tags and saved filters of the Media and Presentations tabs,
//! through the core.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    AddLanguage, AddMedia, ApiError, CreateFolder, CreateLibrary, DeleteFilter, DeleteFolder,
    Event, FolderTab, GetItem, GetLibraryState, ListFolders, ListTags, MoveToFolder, RenameFolder,
    SaveFilter, Search, SetTags, Undo,
};
use opal_core::{CoreBuilder, CoreHandle};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-folders-{name}-{}-{}",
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
    async fn new(name: &str, watching: bool) -> Self {
        let dir = TempDir::new(name);
        let cache = TempDir::new(&format!("{name}-cache"));
        let core = CoreBuilder::new()
            .library_cache_dir(&cache.0)
            .library_watching(watching, opal_library::watch::DEBOUNCE)
            .spawn();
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

    /// Adds pictures by name, returning their ids in order.
    async fn pictures(&self, names: &[&str]) -> Vec<String> {
        let mut ids = Vec::new();
        for name in names {
            let file = self.dir.0.join(format!("{name}.png"));
            std::fs::write(&file, name.as_bytes()).unwrap();
            let receipt = self
                .core
                .dispatch(AddMedia {
                    paths: vec![file.to_string_lossy().into_owned()],
                })
                .await
                .unwrap();
            ids.extend(receipt.events.iter().filter_map(|event| match event {
                Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                _ => None,
            }));
        }
        // New media go in a folder for the month; these tests start with
        // them at the top of the tab, without that folder.
        self.core
            .dispatch(MoveToFolder {
                items: ids.clone(),
                folder: String::new(),
            })
            .await
            .unwrap();
        let media = self.library().join("media");
        for year in std::fs::read_dir(&media).unwrap().flatten() {
            if year.path().is_dir() {
                for month in std::fs::read_dir(year.path()).unwrap().flatten() {
                    let _ = std::fs::remove_dir(month.path());
                }
                let _ = std::fs::remove_dir(year.path());
            }
        }
        ids
    }

    async fn titles(&self, search: Search) -> Vec<String> {
        self.core
            .ask(Search {
                kinds: vec!["media".into()],
                sort: opal_api::SearchSort::Title,
                ..search
            })
            .await
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| hit.item.title)
            .collect()
    }
}

#[tokio::test]
#[allow(
    clippy::too_many_lines,
    reason = "one story, from a new folder to deleting it"
)]
async fn folders_are_made_used_renamed_and_deleted() {
    let setup = Setup::new("folders", false).await;
    let core = &setup.core;
    let ids = setup.pictures(&["snow", "sun"]).await;

    let receipt = core
        .dispatch(CreateFolder {
            tab: FolderTab::Media,
            path: "Seasons/Winter".into(),
        })
        .await
        .unwrap();
    assert!(receipt.events.iter().any(|e| matches!(
        e,
        Event::LibraryFoldersChanged {
            tab: FolderTab::Media,
            external: false
        }
    )));
    assert!(setup.library().join("media/Seasons/Winter").is_dir());
    assert!(matches!(
        core.dispatch(CreateFolder {
            tab: FolderTab::Media,
            path: "seasons".into(),
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    // Moving keeps the id; the file moves.
    let receipt = core
        .dispatch(MoveToFolder {
            items: vec![ids[0].clone()],
            folder: "Seasons/Winter".into(),
        })
        .await
        .unwrap();
    assert!(receipt.events.iter().any(|e| matches!(
        e,
        Event::LibraryItemChanged { id, path, .. }
            if id == &ids[0] && path == "media/Seasons/Winter/snow.opal"
    )));
    let info = core.ask(GetItem { id: ids[0].clone() }).await.unwrap().info;
    assert_eq!(info.folder, "Seasons/Winter");
    let folders = core
        .ask(ListFolders {
            tab: FolderTab::Media,
        })
        .await
        .unwrap()
        .folders;
    assert_eq!(
        folders
            .iter()
            .map(|f| (f.path.as_str(), f.name.as_str(), f.items))
            .collect::<Vec<_>>(),
        [("Seasons", "Seasons", 1), ("Seasons/Winter", "Winter", 1)]
    );

    // Browsing a folder, and searching everything in it.
    let at_top = setup
        .titles(Search {
            folder: Some(String::new()),
            ..Search::default()
        })
        .await;
    assert_eq!(at_top, ["sun"]);
    let inside = setup
        .titles(Search {
            folder: Some("Seasons".into()),
            subfolders: true,
            ..Search::default()
        })
        .await;
    assert_eq!(inside, ["snow"]);

    // Undo puts it back.
    core.dispatch(Undo {}).await.unwrap();
    assert_eq!(
        core.ask(GetItem { id: ids[0].clone() })
            .await
            .unwrap()
            .info
            .folder,
        ""
    );
    core.dispatch(opal_api::Redo {}).await.unwrap();

    core.dispatch(RenameFolder {
        tab: FolderTab::Media,
        path: "Seasons".into(),
        name: "Weather".into(),
    })
    .await
    .unwrap();
    assert_eq!(
        core.ask(GetItem { id: ids[0].clone() })
            .await
            .unwrap()
            .info
            .folder,
        "Weather/Winter"
    );

    // Deleting a folder keeps what was in it.
    core.dispatch(DeleteFolder {
        tab: FolderTab::Media,
        path: "Weather".into(),
    })
    .await
    .unwrap();
    assert_eq!(
        core.ask(GetItem { id: ids[0].clone() })
            .await
            .unwrap()
            .info
            .folder,
        "Winter"
    );
    assert!(!setup.library().join("media/Weather").exists());
}

#[tokio::test]
async fn tags_are_set_listed_and_filtered_by() {
    let setup = Setup::new("tags", false).await;
    let core = &setup.core;
    let ids = setup.pictures(&["snow", "star", "sun"]).await;
    core.dispatch(SetTags {
        id: ids[0].clone(),
        tags: vec![" Christmas ".into(), "Winter".into(), "christmas".into()],
        others: Vec::new(),
        merge: false,
        remove: Vec::new(),
    })
    .await
    .unwrap();
    core.dispatch(SetTags {
        id: ids[1].clone(),
        tags: vec!["Christmas".into()],
        others: Vec::new(),
        merge: false,
        remove: Vec::new(),
    })
    .await
    .unwrap();
    let item = core.ask(GetItem { id: ids[0].clone() }).await.unwrap().item;
    assert_eq!(item["tags"], serde_json::json!(["Christmas", "Winter"]));

    let tags = core
        .ask(ListTags {
            tab: Some(FolderTab::Media),
        })
        .await
        .unwrap()
        .tags;
    assert_eq!(
        tags.iter()
            .map(|t| (t.tag.as_str(), t.items))
            .collect::<Vec<_>>(),
        [("Christmas", 2), ("Winter", 1)]
    );
    let christmas = setup
        .titles(Search {
            tags: vec!["christmas".into()],
            ..Search::default()
        })
        .await;
    assert_eq!(christmas, ["snow", "star"]);

    // Undo takes a tag change back.
    core.dispatch(Undo {}).await.unwrap();
    let star = core.ask(GetItem { id: ids[1].clone() }).await.unwrap().item;
    assert!(star.get("tags").is_none());
}

#[tokio::test]
async fn filters_are_saved_in_the_library() {
    let setup = Setup::new("filters", false).await;
    let core = &setup.core;
    let receipt = core
        .dispatch(SaveFilter {
            tab: FolderTab::Media,
            name: "Christmas loops".into(),
            query: "snow".into(),
            folder: Some("Backgrounds".into()),
            tags: vec!["Christmas".into()],
            types: vec!["video".into()],
            favourites: false,
        })
        .await
        .unwrap();
    assert!(matches!(
        &receipt.events[..],
        [Event::LibraryFiltersChanged { filters }] if filters.len() == 1
    ));
    // The same name replaces it.
    core.dispatch(SaveFilter {
        tab: FolderTab::Media,
        name: "christmas loops".into(),
        query: "star".into(),
        folder: None,
        tags: Vec::new(),
        types: Vec::new(),
        favourites: true,
    })
    .await
    .unwrap();
    let state = core.ask(GetLibraryState {}).await.unwrap();
    let filters = state.library.unwrap().saved_filters;
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].query, "star");
    assert!(filters[0].favourites);
    let manifest = std::fs::read_to_string(setup.library().join("library.opal-library")).unwrap();
    assert!(manifest.contains("\"savedFilters\""));

    core.dispatch(DeleteFilter {
        tab: FolderTab::Media,
        name: "CHRISTMAS LOOPS".into(),
    })
    .await
    .unwrap();
    let state = core.ask(GetLibraryState {}).await.unwrap();
    assert_eq!(state.library.unwrap().saved_filters, []);
    assert!(matches!(
        core.dispatch(DeleteFilter {
            tab: FolderTab::Media,
            name: "Gone".into(),
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_watcher_sees_folders_and_moves_made_outside_opal() {
    let setup = Setup::new("folders-watch", true).await;
    let core = &setup.core;
    let ids = setup.pictures(&["snow"]).await;
    let mut events = core.subscribe();
    // Let the watcher finish with Opal's own writes (it waits for the folder
    // to be quiet for the debounce), so they don't share a batch with the
    // move below.
    tokio::time::sleep(opal_library::watch::DEBOUNCE * 3).await;

    // Someone makes a folder and moves the file into it in Finder.
    let library = setup.library();
    std::fs::create_dir_all(library.join("media/Moved")).unwrap();
    std::fs::rename(
        library.join("media/snow.opal"),
        library.join("media/Moved/snow.opal"),
    )
    .unwrap();
    let mut moved = false;
    let mut folders = false;
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while !(moved && folders) {
            let record = events.recv().await.unwrap();
            match record.event {
                Event::LibraryItemChanged {
                    id,
                    path,
                    external: true,
                    ..
                } if id == ids[0] && path == "media/Moved/snow.opal" => {
                    moved = true;
                }
                Event::LibraryFoldersChanged {
                    tab: FolderTab::Media,
                    external: true,
                } => folders = true,
                _ => {}
            }
        }
    })
    .await
    .expect("the move and the folder were seen");
    let found = setup
        .titles(Search {
            folder: Some("Moved".into()),
            ..Search::default()
        })
        .await;
    assert_eq!(found, ["snow"]);
}

#[tokio::test]
async fn languages_of_the_library_own_are_kept_in_it() {
    let setup = Setup::new("languages", false).await;
    let core = &setup.core;
    let receipt = core
        .dispatch(AddLanguage {
            tag: "en-x-kriol".into(),
            name: "  Kriol ".into(),
        })
        .await
        .unwrap();
    assert!(matches!(
        &receipt.events[..],
        [Event::LibraryLanguagesChanged { languages }]
            if languages.len() == 1 && languages[0].name == "Kriol"
    ));
    // The same tag again renames it; the same name changes nothing.
    core.dispatch(AddLanguage {
        tag: "EN-x-Kriol".into(),
        name: "Kimberley Kriol".into(),
    })
    .await
    .unwrap();
    let receipt = core
        .dispatch(AddLanguage {
            tag: "en-x-kriol".into(),
            name: "Kimberley Kriol".into(),
        })
        .await
        .unwrap();
    assert_eq!(receipt.events, [] as [opal_api::Event; 0]);
    let state = core.ask(GetLibraryState {}).await.unwrap();
    let languages = state.library.unwrap().languages;
    assert_eq!(languages.len(), 1);
    assert_eq!(languages[0].tag, "en-x-kriol");
    assert_eq!(languages[0].name, "Kimberley Kriol");
    let manifest = std::fs::read_to_string(setup.library().join("library.opal-library")).unwrap();
    assert!(manifest.contains("\"languages\""));

    // Standard tags and empty names are refused.
    for (tag, name) in [("fr", "French"), ("en-x-kriol", " "), ("en-x", "Kriol")] {
        let result = core
            .dispatch(AddLanguage {
                tag: tag.into(),
                name: name.into(),
            })
            .await;
        assert!(
            matches!(result, Err(ApiError::InvalidArguments { .. })),
            "{tag}"
        );
    }
}

/// The Media tab renames a row in place and counts each type for its
/// sidebar with a search for no hits.
#[tokio::test]
async fn media_is_renamed_in_place_and_counted_by_type() {
    let setup = Setup::new("rename-count", false).await;
    let ids = setup.pictures(&["Sunrise", "Lake"]).await;
    setup
        .core
        .dispatch(opal_api::RenameItem {
            id: ids[0].clone(),
            title: " Dawn ".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        setup.titles(Search::default()).await,
        ["Dawn", "Lake"],
        "renamed, as typed less its spaces"
    );
    // The file keeps its name.
    assert!(setup.library().join("media/Sunrise.png").exists());
    let count = |kind: &str| Search {
        kinds: vec!["media".into(), "camera".into()],
        types: vec![kind.into()],
        limit: Some(0),
        ..Search::default()
    };
    let images = setup.core.ask(count("image")).await.unwrap();
    assert_eq!(images.total, 2);
    assert_eq!(images.hits.len(), 0);
    assert_eq!(setup.core.ask(count("video")).await.unwrap().total, 0);
}
