//! Opening the user guide (`app.open_user_guide`): the pages are written to
//! the guide folder and the files port shows the one asked for, in the
//! app's guide window, or in the browser when the app has none.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use opal_api::{ApiError, OpenUserGuide};
use opal_core::CoreBuilder;

/// A files port with a guide window, that remembers what it showed there.
#[derive(Default)]
struct Opened(Mutex<Vec<PathBuf>>);

impl opal_core::ports::FilesPort for Opened {
    fn reveal(&self, _path: &Path) -> Result<(), String> {
        Err("not used".into())
    }

    fn open(&self, _path: &Path) -> Result<(), String> {
        Err("the guide goes in its window, not the browser".into())
    }

    fn show_user_guide(&self, path: &Path) -> Result<(), String> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

/// A files port without a guide window: the guide opens in the browser.
#[derive(Default)]
struct Browser(Mutex<Vec<PathBuf>>);

impl opal_core::ports::FilesPort for Browser {
    fn reveal(&self, _path: &Path) -> Result<(), String> {
        Err("not used".into())
    }

    fn open(&self, path: &Path) -> Result<(), String> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

#[tokio::test]
async fn opens_the_contents_or_a_topic() {
    let dir = std::env::temp_dir().join(format!("opal-core-guide-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let opened = Arc::new(Opened::default());
    let core = CoreBuilder::new()
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .files_port(opened.clone())
        .user_guide_dir(&dir)
        .spawn();

    let receipt = core
        .dispatch(OpenUserGuide {
            topic: None,
            in_browser: false,
        })
        .await
        .unwrap();
    assert!(
        receipt.events.is_empty(),
        "opening the guide changes nothing"
    );
    core.dispatch(OpenUserGuide {
        topic: Some("services".into()),
        in_browser: false,
    })
    .await
    .unwrap();
    assert_eq!(
        *opened.0.lock().unwrap(),
        [dir.join("index.html"), dir.join("services.html")]
    );
    let page = std::fs::read_to_string(dir.join("services.html")).unwrap();
    assert!(page.contains("<h1>Services</h1>"));

    let error = core
        .dispatch(OpenUserGuide {
            topic: Some("nothing-like-it".into()),
            in_browser: false,
        })
        .await
        .unwrap_err();
    assert!(
        matches!(&error, ApiError::InvalidArguments { problem, .. } if problem.contains("getting-started")),
        "{error:?}"
    );
    assert_eq!(opened.0.lock().unwrap().len(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn opens_in_the_browser_without_a_guide_window() {
    let dir = std::env::temp_dir().join(format!("opal-core-guide-browser-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let browser = Arc::new(Browser::default());
    let core = CoreBuilder::new()
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .files_port(browser.clone())
        .user_guide_dir(&dir)
        .spawn();
    core.dispatch(OpenUserGuide {
        topic: Some("services".into()),
        in_browser: false,
    })
    .await
    .unwrap();
    assert_eq!(*browser.0.lock().unwrap(), [dir.join("services.html")]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn says_when_the_guide_cant_be_opened() {
    let dir = std::env::temp_dir().join(format!("opal-core-guide-none-{}", std::process::id()));
    let core = CoreBuilder::new()
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .user_guide_dir(&dir)
        .spawn();
    let error = core
        .dispatch(OpenUserGuide {
            topic: None,
            in_browser: false,
        })
        .await
        .unwrap_err();
    assert!(matches!(error, ApiError::FileError { .. }), "{error:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn opens_in_the_browser_when_asked() {
    let dir = std::env::temp_dir().join(format!("opal-core-guide-asked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let browser = Arc::new(Browser::default());
    let core = CoreBuilder::new()
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .files_port(browser.clone())
        .user_guide_dir(&dir)
        .spawn();
    core.dispatch(OpenUserGuide {
        topic: Some("bibles".into()),
        in_browser: true,
    })
    .await
    .unwrap();
    assert_eq!(*browser.0.lock().unwrap(), [dir.join("bibles.html")]);
    std::fs::remove_dir_all(&dir).unwrap();
}
