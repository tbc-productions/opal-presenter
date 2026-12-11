//! A service saved as a presentation: each item's section ends with a
//! slide that shows the church logo, or is blank in the section's theme
//! when there is no logo. Slides exported on their own end with nothing.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use opal_api::{
    AddToService, CreateLibrary, Event, ExportServiceSlides, NewService, SaveItem, SetLogo,
};
use opal_core::ports::{SectionEnd, SlideSection, SlidesFormat, SlidesPort};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::json;

/// Keeps what it was asked to write: each section's name and ending.
#[derive(Default)]
struct Recorder(Mutex<Vec<(String, Option<SectionEnd>)>>);

impl SlidesPort for Recorder {
    fn export(
        &self,
        _title: &str,
        sections: &[SlideSection],
        _format: SlidesFormat,
        _path: &std::path::Path,
    ) -> Result<(), String> {
        let mut seen = self.0.lock().unwrap();
        seen.clear();
        seen.extend(sections.iter().map(|s| (s.name.clone(), s.closing.clone())));
        Ok(())
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "opal-core-slides-export-{name}-{}",
            std::process::id()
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

/// A core with a two-item service, and what its exports are given.
async fn two_item_service(name: &str) -> (CoreHandle, TempDir, TempDir, Arc<Recorder>) {
    let dir = TempDir::new(name);
    let cache = TempDir::new(&format!("{name}-cache"));
    let recorder = Arc::new(Recorder::default());
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .slides_port(recorder.clone())
        .spawn();
    core.dispatch(CreateLibrary {
        path: dir.0.join("Library").to_string_lossy().into_owned(),
        name: "Church".into(),
    })
    .await
    .unwrap();
    core.dispatch(NewService {
        title: Some("Sunday".into()),
        date: None,
    })
    .await
    .unwrap();
    for (title, words) in [
        ("Amazing Grace", "Amazing grace"),
        ("Notices", "Morning tea"),
    ] {
        let events = core
            .dispatch(SaveItem {
                item: json!({
                    "kind": "song",
                    "title": title,
                    "content": {"sections": [{"id": "v1", "type": "verse", "slides": [[words]]}]}
                }),
            })
            .await
            .unwrap()
            .events;
        let id = events
            .iter()
            .find_map(|event| match event {
                Event::LibraryItemAdded { id, .. } => Some(id.clone()),
                _ => None,
            })
            .unwrap();
        core.dispatch(AddToService {
            item: id,
            variation: None,
            at: None,
            others: Vec::new(),
        })
        .await
        .unwrap();
    }
    (core, dir, cache, recorder)
}

#[tokio::test]
async fn each_section_ends_with_the_logo_when_one_is_set() {
    let (core, dir, _cache, recorder) = two_item_service("logo").await;
    let picture = dir.0.join("church.png");
    let png = b"\x89PNG\r\n\x1a\n not really, but it starts like one".to_vec();
    std::fs::write(&picture, &png).unwrap();
    core.dispatch(SetLogo {
        path: Some(picture.to_string_lossy().into_owned()),
        name: None,
    })
    .await
    .unwrap();
    core.dispatch(ExportServiceSlides {
        path: dir.0.join("service.pptx").to_string_lossy().into_owned(),
    })
    .await
    .unwrap();
    let seen = recorder.0.lock().unwrap();
    assert_eq!(seen.len(), 2);
    for (_, closing) in seen.iter() {
        match closing {
            Some(SectionEnd::Logo(logo)) => assert_eq!(*logo.bytes, png),
            other => panic!("expected the logo, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn without_a_logo_each_section_ends_with_a_blank_theme_slide() {
    let (core, dir, _cache, recorder) = two_item_service("blank").await;
    core.dispatch(ExportServiceSlides {
        path: dir.0.join("service.odp").to_string_lossy().into_owned(),
    })
    .await
    .unwrap();
    let seen = recorder.0.lock().unwrap();
    let names: Vec<_> = seen.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Amazing Grace", "Notices"]);
    assert!(
        seen.iter()
            .all(|(_, c)| matches!(c, Some(SectionEnd::Blank)))
    );
}
