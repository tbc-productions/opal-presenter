//! The libraries this computer knows: listed, renamed, moved and taken off
//! the list, never leaving fewer than one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    CreateLibrary, Event, ForgetLibrary, GetLibraryState, GetLibraryStats, ListLibraries,
    MoveLibrary, RenameLibrary,
};
use opal_core::CoreBuilder;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-libraries-{name}-{}-{}",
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

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[tokio::test]
async fn libraries_are_listed_renamed_moved_and_removed() {
    let dir = TempDir::new("list");
    let cache = TempDir::new("list-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .spawn();
    let first = dir.0.join("Church");
    let second = dir.0.join("Youth");
    for (path, name) in [(&first, "Church"), (&second, "Youth")] {
        core.dispatch(CreateLibrary {
            path: text(path),
            name: name.into(),
        })
        .await
        .unwrap();
    }
    let list = core.ask(ListLibraries {}).await.unwrap();
    let names: Vec<(Option<&str>, bool)> = list
        .libraries
        .iter()
        .map(|l| (l.name.as_deref(), l.open))
        .collect();
    assert_eq!(names, [(Some("Church"), false), (Some("Youth"), true)]);

    // Renaming the open library, and one that isn't open.
    for (path, name) in [(&second, "Youth group"), (&first, "Main church")] {
        let receipt = core
            .dispatch(RenameLibrary {
                path: text(path),
                name: name.into(),
            })
            .await
            .unwrap();
        assert!(receipt.events.contains(&Event::LibrariesChanged {}));
    }
    let state = core.ask(GetLibraryState {}).await.unwrap();
    assert_eq!(state.library.unwrap().name, "Youth group");
    assert_eq!(
        opal_library::library_name(&first).as_deref(),
        Some("Main church")
    );

    // The open library can't be taken off the list.
    let forget = |path: &Path| ForgetLibrary { path: text(path) };
    assert!(core.dispatch(forget(&second)).await.is_err());

    // Moving the open library moves its folder and opens it there.
    let elsewhere = dir.0.join("Elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    core.dispatch(MoveLibrary {
        path: text(&second),
        into: text(&elsewhere),
    })
    .await
    .unwrap();
    let moved = elsewhere.join("Youth");
    assert!(!second.exists());
    assert!(moved.join("library.opal-library").is_file());
    let state = core.ask(GetLibraryState {}).await.unwrap();
    assert_eq!(
        Path::new(&state.library.unwrap().root)
            .canonicalize()
            .unwrap(),
        moved.canonicalize().unwrap()
    );
    let list = core.ask(ListLibraries {}).await.unwrap();
    assert_eq!(list.libraries.len(), 2);
    assert!(list.libraries.iter().all(|l| l.name.is_some()));

    // The other one can be taken off; its files stay.
    let receipt = core.dispatch(forget(&first)).await.unwrap();
    assert!(receipt.events.contains(&Event::LibrariesChanged {}));
    assert!(first.join("library.opal-library").is_file());
    assert_eq!(core.ask(ListLibraries {}).await.unwrap().libraries.len(), 1);
    // There is always one library.
    assert!(core.dispatch(forget(&moved)).await.is_err());
}

#[tokio::test]
async fn a_known_library_is_counted_without_opening_it() {
    let dir = TempDir::new("stats");
    let cache = TempDir::new("stats-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .library_watching(false, opal_library::watch::DEBOUNCE)
        .spawn();
    let first = dir.0.join("Church");
    let second = dir.0.join("Youth");
    for (path, name) in [(&first, "Church"), (&second, "Youth")] {
        core.dispatch(CreateLibrary {
            path: text(path),
            name: name.into(),
        })
        .await
        .unwrap();
    }
    // Church isn't open; two item files and a song's file are added to it.
    std::fs::create_dir_all(first.join("songs/a.opal.files")).unwrap();
    std::fs::write(first.join("songs/a.opal"), b"{}").unwrap();
    std::fs::write(first.join("songs/b.opal"), b"{}").unwrap();
    std::fs::write(first.join("songs/a.opal.files/track.mp3"), [0; 100]).unwrap();
    let stats = core
        .ask(GetLibraryStats { path: text(&first) })
        .await
        .unwrap();
    assert_eq!(stats.items, 2);
    let manifest = std::fs::metadata(first.join("library.opal-library"))
        .unwrap()
        .len();
    assert!(stats.bytes >= 104 + manifest, "{}", stats.bytes);

    // A folder this computer doesn't know isn't looked at.
    let stranger = dir.0.join("Stranger");
    std::fs::create_dir_all(&stranger).unwrap();
    assert!(
        core.ask(GetLibraryStats {
            path: text(&stranger)
        })
        .await
        .is_err()
    );
    // A known library whose folder has gone is an error, not zero.
    std::fs::remove_dir_all(&first).unwrap();
    assert!(
        core.ask(GetLibraryStats { path: text(&first) })
            .await
            .is_err()
    );
}

#[test]
fn a_folder_is_moved_whole_and_never_over_another() {
    let dir = TempDir::new("move-folder");
    let from = dir.0.join("From");
    std::fs::create_dir_all(from.join("songs")).unwrap();
    std::fs::write(from.join("songs/one.opal"), b"made-up words").unwrap();
    let to = dir.0.join("To");
    opal_library::move_folder(&from, &to, &|_, _| {}).unwrap();
    assert!(!from.exists());
    assert_eq!(
        std::fs::read(to.join("songs/one.opal")).unwrap(),
        b"made-up words"
    );
    // Something already there is never replaced, and nothing moves.
    std::fs::create_dir_all(&from).unwrap();
    assert!(opal_library::move_folder(&from, &to, &|_, _| {}).is_err());
    assert!(from.exists());
}
