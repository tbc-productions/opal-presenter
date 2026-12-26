//! Thumbnails through the core (`library.thumbnail`): what each kind of
//! item pictures, a missing file, a file that can't be drawn, and custom
//! slides drawn whole.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use opal_api::{AddMedia, CreateLibrary, Event, GetThumbnail, SaveItem, ThumbnailMissing};
use opal_core::CoreBuilder;
use opal_core::ports::{DrawnThumbnail, ThumbnailPort, ThumbnailSource};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-thumbnails-{name}-{}-{}",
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

/// A 2 × 1 PNG header: enough to be measured.
fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(2u32.to_be_bytes());
    bytes.extend(1u32.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0]);
    bytes
}

/// Notes what it is asked to draw; files whose words say "broken" can't
/// be drawn.
#[derive(Default)]
struct Recording(Mutex<Vec<ThumbnailSource>>);

impl ThumbnailPort for Recording {
    fn draw(&self, source: &ThumbnailSource, _longest: u32) -> Result<DrawnThumbnail, String> {
        let path = match source {
            ThumbnailSource::Picture(path)
            | ThumbnailSource::Video { path, .. }
            | ThumbnailSource::PdfPage { path, .. }
            | ThumbnailSource::DrawnSlide { path, .. } => Some(path),
            ThumbnailSource::Slide(_) => None,
        };
        if path.is_some_and(|path| std::fs::read(path).unwrap_or_default() == b"broken") {
            return Err("not a picture".into());
        }
        self.0.lock().unwrap().push(source.clone());
        Ok(DrawnThumbnail {
            width: 2,
            height: 1,
            png: png(),
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn items_picture_their_files() {
    let dir = TempDir::new("items");
    let cache = TempDir::new("items-cache");
    let thumbnails = TempDir::new("items-thumbnails");
    let port = Arc::new(Recording::default());
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .thumbnail_cache_dir(&thumbnails.0)
        .thumbnail_port(port.clone())
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .spawn();
    core.dispatch(CreateLibrary {
        path: dir.0.join("Library").to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    let add = |name: &str, words: &[u8]| {
        let file = dir.0.join(name);
        std::fs::write(&file, words).unwrap();
        let core = core.clone();
        async move {
            let receipt = core
                .dispatch(AddMedia {
                    paths: vec![file.to_string_lossy().into_owned()],
                })
                .await
                .unwrap();
            receipt
                .events
                .iter()
                .find_map(|event| match event {
                    Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                    _ => None,
                })
                .unwrap()
        }
    };
    let picture = add("sunrise.png", b"a made-up picture").await;
    let video = add("waves.mp4", b"a made-up video").await;
    let sound = add("prelude.mp3", b"a made-up sound").await;
    let broken = add("broken.png", b"broken").await;
    let thumbnail = |id: &str, index: Option<u32>| {
        let core = core.clone();
        let id = id.to_owned();
        async move {
            core.ask(GetThumbnail {
                id,
                index,
                library: None,
            })
            .await
            .unwrap()
        }
    };

    // A picture: drawn once, kept in the cache folder, not the library.
    let first = thumbnail(&picture, None).await;
    assert_eq!((first.width, first.height, first.missing), (2, 1, None));
    let kept = PathBuf::from(first.path.clone().unwrap());
    assert!(kept.starts_with(&thumbnails.0), "{kept:?}");
    assert_eq!(thumbnail(&picture, None).await, first);
    // A video: a frame a little way in (no length known: a second).
    let moving = thumbnail(&video, None).await;
    assert!(moving.path.is_some());
    {
        let drawn = port.0.lock().unwrap();
        assert_eq!(drawn.len(), 2, "the picture was drawn once: {drawn:?}");
        assert!(matches!(&drawn[0], ThumbnailSource::Picture(_)));
        assert!(matches!(&drawn[1], ThumbnailSource::Video { at, .. } if (*at - 1.0).abs() < 1e-9));
    }

    // Sound has none; a picture has no second slide.
    assert_eq!(
        thumbnail(&sound, None).await.missing,
        Some(ThumbnailMissing::NoPicture)
    );
    assert_eq!(
        thumbnail(&picture, Some(1)).await.missing,
        Some(ThumbnailMissing::NoPicture)
    );
    // A file that can't be drawn.
    assert_eq!(
        thumbnail(&broken, None).await.missing,
        Some(ThumbnailMissing::Unreadable)
    );
    // A file gone from the library.
    for entry in walk(&dir.0.join("Library").join("media")) {
        if std::fs::read(&entry).unwrap_or_default() == b"a made-up video" {
            std::fs::remove_file(entry).unwrap();
        }
    }
    assert_eq!(
        thumbnail(&video, None).await.missing,
        Some(ThumbnailMissing::FileMissing)
    );
}

/// Every file under `dir`.
fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}

#[tokio::test]
async fn media_and_presentations_can_be_grids() {
    use opal_api::{GetSettings, LibraryTab, LibraryView, SetLibraryView};
    let core = CoreBuilder::new().spawn();
    let receipt = core
        .dispatch(SetLibraryView {
            tab: LibraryTab::Media,
            view: LibraryView::Grid,
        })
        .await
        .unwrap();
    assert!(receipt.events.iter().any(|event| matches!(
        event,
        Event::LibraryViewChanged {
            tab: LibraryTab::Media,
            view: LibraryView::Grid
        }
    )));
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(
        settings.library_views.get(&LibraryTab::Media),
        Some(&LibraryView::Grid)
    );
    // Back to a list: nothing is kept for the tab.
    core.dispatch(SetLibraryView {
        tab: LibraryTab::Media,
        view: LibraryView::List,
    })
    .await
    .unwrap();
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert!(settings.library_views.is_empty());
    // Songs are always a list.
    assert!(
        core.dispatch(SetLibraryView {
            tab: LibraryTab::Songs,
            view: LibraryView::Grid,
        })
        .await
        .is_err()
    );
}

/// The id of the item a receipt says was added or saved.
fn saved(events: &[Event]) -> String {
    events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } | Event::LibraryItemChanged { id, .. } => {
                Some(id.clone())
            }
            _ => None,
        })
        .expect("an item was saved")
}

#[tokio::test(flavor = "multi_thread")]
async fn custom_slides_are_drawn_whole_in_their_theme() {
    let dir = TempDir::new("slides");
    let cache = TempDir::new("slides-cache");
    let thumbnails = TempDir::new("slides-thumbnails");
    let port = Arc::new(Recording::default());
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .thumbnail_cache_dir(&thumbnails.0)
        .thumbnail_port(port.clone())
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .spawn();
    core.dispatch(CreateLibrary {
        path: dir.0.join("Library").to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    // A plain theme (a colour, no picture) and custom slides that use it.
    let theme = saved(
        &core
            .dispatch(SaveItem {
                item: serde_json::json!({"kind": "theme", "title": "Navy", "content": {}}),
            })
            .await
            .unwrap()
            .events,
    );
    let slides = |words: &str| {
        serde_json::json!({
            "kind": "slides",
            "title": "Welcome",
            "theme": {"ref": theme},
            "content": {"sections": [
                {"id": "s1", "type": "other", "slides": [[words], ["Coffee after the service"]]}
            ]}
        })
    };
    let id = saved(
        &core
            .dispatch(SaveItem {
                item: slides("Welcome to church"),
            })
            .await
            .unwrap()
            .events,
    );
    let thumbnail = |index: u32| {
        let core = core.clone();
        let id = id.clone();
        async move {
            core.ask(GetThumbnail {
                id,
                index: Some(index),
                library: None,
            })
            .await
            .unwrap()
        }
    };

    // Each slide has its own picture, drawn with its words and theme,
    // even without a background picture.
    let first = thumbnail(0).await;
    assert_eq!(first.missing, None);
    let second = thumbnail(1).await;
    assert_ne!(first.path, second.path, "each slide is its own picture");
    assert_eq!(
        thumbnail(2).await.missing,
        Some(ThumbnailMissing::NoPicture)
    );
    {
        let drawn = port.0.lock().unwrap();
        let ThumbnailSource::Slide(slide) = &drawn[0] else {
            panic!("a custom slide is drawn whole: {drawn:?}");
        };
        assert_eq!(slide.index, 0);
        assert_eq!(slide.item.title, "Welcome");
        assert_eq!(
            slide.theme.as_ref().map(|theme| theme.title.as_str()),
            Some("Navy")
        );
        assert!(slide.video.is_none());
    }

    // Kept until the slides change; then drawn again.
    assert_eq!(thumbnail(0).await, first);
    assert_eq!(port.0.lock().unwrap().len(), 2);
    let mut changed = slides("Welcome home");
    changed["id"] = serde_json::Value::String(id.clone());
    core.dispatch(SaveItem { item: changed }).await.unwrap();
    assert_ne!(thumbnail(0).await.path, first.path);
    assert_eq!(port.0.lock().unwrap().len(), 3);
}
