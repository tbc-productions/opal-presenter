//! Showing an item's file in the file manager (`library.show_in_folder`),
//! through the core and its files port.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use opal_api::{AddMedia, ApiError, CreateLibrary, Event, SaveItem, ShowInFolder};
use opal_core::CoreBuilder;
use serde_json::json;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-folder-{name}-{}-{}",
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

/// A files port that remembers what it was asked to show.
#[derive(Default)]
struct Shown(Mutex<Vec<PathBuf>>);

impl opal_core::ports::FilesPort for Shown {
    fn reveal(&self, path: &Path) -> Result<(), String> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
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

#[allow(clippy::too_many_lines, reason = "one story, step by step")]
#[tokio::test]
async fn items_are_shown_in_their_folders() {
    let dir = TempDir::new("library");
    let cache = TempDir::new("cache");
    let shown = Arc::new(Shown::default());
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .files_port(shown.clone())
        .spawn();

    // Nothing to show before a library is open.
    let error = core
        .dispatch(ShowInFolder {
            id: "x".into(),
            others: Vec::new(),
        })
        .await
        .unwrap_err();
    assert!(
        matches!(error, ApiError::NoLibrary | ApiError::ItemNotFound { .. }),
        "{error:?}"
    );

    let root = dir.0.join("Library");
    core.dispatch(CreateLibrary {
        path: root.to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();

    // A song: its own file.
    let song = added_id(
        &core
            .dispatch(SaveItem {
                item: json!({
                    "kind": "song",
                    "title": "Amazing Grace",
                    "content": {"sections": [
                        {"id": "v1", "type": "verse", "slides": [["Amazing grace"]]}
                    ]}
                }),
            })
            .await
            .unwrap()
            .events,
    );
    let receipt = core
        .dispatch(ShowInFolder {
            id: song.clone(),
            others: Vec::new(),
        })
        .await
        .unwrap();
    assert!(receipt.events.is_empty(), "nothing changes");

    // A picture: the stored picture, not the item.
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
    core.dispatch(ShowInFolder {
        id: sunrise,
        others: Vec::new(),
    })
    .await
    .unwrap();

    let paths = shown.0.lock().unwrap().clone();
    assert_eq!(paths.len(), 2);
    assert!(paths[0].starts_with(&root), "{}", paths[0].display());
    assert_eq!(
        paths[0].extension().and_then(|e| e.to_str()),
        Some("opal"),
        "{}",
        paths[0].display()
    );
    assert!(paths[1].starts_with(&root), "{}", paths[1].display());
    assert_eq!(
        paths[1].extension().and_then(|e| e.to_str()),
        Some("png"),
        "{}",
        paths[1].display()
    );
    assert_eq!(std::fs::read(&paths[1]).unwrap(), png, "the stored copy");

    // An item the library doesn't have.
    let error = core
        .dispatch(ShowInFolder {
            id: "no-such-item".into(),
            others: Vec::new(),
        })
        .await
        .unwrap_err();
    assert!(matches!(error, ApiError::ItemNotFound { .. }), "{error:?}");

    // A file that has gone: said so, and nothing is shown.
    std::fs::remove_file(&paths[0]).unwrap();
    let error = core
        .dispatch(ShowInFolder {
            id: song,
            others: Vec::new(),
        })
        .await
        .unwrap_err();
    assert!(
        matches!(
            error,
            ApiError::FileError { .. } | ApiError::ItemNotFound { .. }
        ),
        "{error:?}"
    );
    assert_eq!(shown.0.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn without_a_files_port_nothing_is_shown() {
    let dir = TempDir::new("plain");
    let cache = TempDir::new("plain-cache");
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
    let song = added_id(
        &core
            .dispatch(SaveItem {
                item: json!({
                    "kind": "song",
                    "title": "Be Still",
                    "content": {"sections": [
                        {"id": "v1", "type": "verse", "slides": [["Be still"]]}
                    ]}
                }),
            })
            .await
            .unwrap()
            .events,
    );
    let error = core
        .dispatch(ShowInFolder {
            id: song,
            others: Vec::new(),
        })
        .await
        .unwrap_err();
    assert!(matches!(error, ApiError::FileError { .. }), "{error:?}");
}

/// A files port that remembers the folders it opened.
#[derive(Default)]
struct Opened(Mutex<Vec<PathBuf>>);

impl opal_core::ports::FilesPort for Opened {
    fn reveal(&self, _path: &Path) -> Result<(), String> {
        Ok(())
    }

    fn open(&self, path: &Path) -> Result<(), String> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

#[tokio::test]
async fn a_known_library_folder_opens_and_no_other() {
    use opal_api::ShowLibraryFolder;
    let dir = TempDir::new("show-folder");
    let cache = TempDir::new("show-folder-cache");
    let opened = Arc::new(Opened::default());
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .files_port(opened.clone())
        .spawn();

    let error = core
        .dispatch(ShowLibraryFolder { path: None })
        .await
        .unwrap_err();
    assert!(matches!(error, ApiError::NoLibrary), "{error:?}");

    let root = dir.0.join("Library");
    core.dispatch(CreateLibrary {
        path: root.to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let receipt = core
        .dispatch(ShowLibraryFolder { path: None })
        .await
        .unwrap();
    assert!(receipt.events.is_empty(), "nothing changes");
    core.dispatch(ShowLibraryFolder {
        path: Some(root.to_string_lossy().into_owned()),
    })
    .await
    .unwrap();

    // Any other folder is refused.
    let error = core
        .dispatch(ShowLibraryFolder {
            path: Some(dir.0.to_string_lossy().into_owned()),
        })
        .await
        .unwrap_err();
    assert!(
        matches!(error, ApiError::InvalidArguments { .. }),
        "{error:?}"
    );

    let opened = opened.0.lock().unwrap().clone();
    assert_eq!(opened.len(), 2);
    assert!(
        opened.iter().all(|path| path.ends_with("Library")),
        "{opened:?}"
    );
}
