//! The conflict chooser and the pack import dialog against a real core and
//! library, through the dialogs' own callbacks.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use opal_api::{
    CreateLibrary, Event, ExportPack, GetLibraryState, ImportFiles, ImportStep, Rescan, SaveItem,
};
use opal_core::CoreBuilder;
use opal_ui::operator::Operator;
use opal_ui::{ConflictModel, LibraryModel, PackModel};
use serde_json::Value;
use slint::{ComponentHandle, Model};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("opal-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pump(millis: u64) {
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::SingleShot,
        Duration::from_millis(millis),
        || {
            let _ = slint::quit_event_loop();
        },
    );
    slint::run_event_loop().unwrap();
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out: {what}"
        );
        pump(20);
    }
}

fn example(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schemas/examples")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

pub(super) fn conflicts_and_packs_through_the_dialogs() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("dialogs");
    let cache = TempDir::new("dialogs-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    let library = dir.0.join("Library");
    runtime
        .block_on(core.dispatch(CreateLibrary {
            path: library.to_string_lossy().into_owned(),
            name: "Church".into(),
        }))
        .unwrap();
    let saved = runtime
        .block_on(core.dispatch(SaveItem {
            item: example("welcome.opal"),
        }))
        .unwrap();
    let path = saved
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, path, .. } => Some((id.clone(), path.clone())),
            _ => None,
        })
        .unwrap();

    // A pack of it, made before the conflict.
    let pack = dir.0.join("welcome.opal-pack");
    runtime
        .block_on(core.dispatch(ExportPack {
            items: vec![path.0.clone()],
            all: false,
            path: pack.to_string_lossy().into_owned(),
        }))
        .unwrap();

    // Dropbox keeps both versions of a file changed on two computers.
    let original = library.join(&path.1);
    let copy = original.with_file_name("welcome (Sam's conflicted copy 2026-11-28).opal");
    let changed = std::fs::read_to_string(&original)
        .unwrap()
        .replace("\"Welcome\"", "\"Welcome everyone\"");
    std::fs::write(&copy, changed).unwrap();
    runtime.block_on(core.dispatch(Rescan {})).unwrap();

    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    let panel = window.global::<LibraryModel<'_>>();
    let conflicts = window.global::<ConflictModel<'_>>();
    let packs = window.global::<PackModel<'_>>();

    wait_for("the conflict notice", || panel.get_conflicts_text() != "");
    panel.invoke_review_conflicts();
    wait_for("the conflict's files", || {
        conflicts.get_files().row_count() == 2
    });
    let files: Vec<_> = conflicts.get_files().iter().collect();
    assert!(files[0].primary && files[0].suggested);
    assert_eq!(files[1].role, "Dropbox’s copy");
    assert!(conflicts.get_explanation().contains("Dropbox"));

    // Keeping the copy as a separate item leaves two items, one file each.
    conflicts.invoke_resolve(1, "keep_separate".into());
    wait_for("the conflict to go", || {
        conflicts.get_files().row_count() == 0
    });
    let state = runtime.block_on(core.ask(GetLibraryState {})).unwrap();
    let info = state.library.unwrap();
    assert_eq!((info.items, info.conflicts), (2, 0));
    conflicts.invoke_close();

    // Importing the pack: the library has that item, changed since, so
    // the default is to import a copy; choose to leave it out instead.
    let mut renamed = example("welcome.opal");
    renamed["title"] = "Welcome, friends".into();
    runtime
        .block_on(core.dispatch(SaveItem { item: renamed }))
        .unwrap();
    // (Import pack… asks with the system's picker; the test gives the path.)
    operator.dev_dialog("pack");
    assert!(packs.get_open());
    packs.invoke_inspect(pack.to_string_lossy().as_ref().into());
    wait_for("the pack's contents", || packs.get_inspected());
    assert_eq!(packs.get_file(), "welcome.opal-pack");
    let rows: Vec<_> = packs.get_rows().iter().collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].choices.row_count(), 3, "{:?}", rows[0].status);
    packs.invoke_choose_item(0, 2);
    packs.invoke_import();
    wait_for("the import", || !packs.get_open());
    let state = runtime.block_on(core.ask(GetLibraryState {})).unwrap();
    assert_eq!(state.library.unwrap().items, 2, "left out");
    drop(operator);
}

/// An import the File menu didn't start (a SongSelect download, or one from
/// the remote) leaves the import card over Songs once it is over.
pub(super) fn an_import_started_elsewhere_leaves_the_card() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("import-card");
    let cache = TempDir::new("import-card-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    runtime
        .block_on(core.dispatch(CreateLibrary {
            path: dir.0.join("Library").to_string_lossy().into_owned(),
            name: "Church".into(),
        }))
        .unwrap();
    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    let panel = window.global::<LibraryModel<'_>>();
    wait_for("the library", || panel.get_open());

    let song = dir.0.join("Made up-lyrics.txt");
    std::fs::write(
        &song,
        "Made up\n\nVerse 1\nOne made-up line\n\nCCLI Song # 123\n",
    )
    .unwrap();
    let mut events = core.subscribe();
    runtime
        .block_on(core.dispatch(ImportFiles {
            path: song.to_string_lossy().into_owned(),
            format: None,
        }))
        .unwrap();
    // It did say how far it had got, which is what puts it on the card.
    let mut shown = false;
    runtime.block_on(async {
        while let Ok(record) = events.recv().await {
            if let Event::LibraryImportProgress { step, .. } = record.event {
                if step == ImportStep::Finished {
                    break;
                }
                shown = true;
            }
        }
    });
    assert!(shown, "no progress was announced");
    pump(300);
    assert_eq!(panel.get_library_imports().row_count(), 0);

    // The button on a running import takes its row away at once, and
    // nothing it announces afterwards brings the row back.
    let songs = dir.0.join("Many");
    std::fs::create_dir_all(&songs).unwrap();
    for n in 0..1500 {
        std::fs::write(
            songs.join(format!("Made up {n}.txt")),
            format!("Made up {n}\n\nVerse 1\nMade-up line {n}\n\nCCLI Song # {n}\n"),
        )
        .unwrap();
    }
    let import = runtime.spawn({
        let core = core.clone();
        async move {
            core.dispatch(ImportFiles {
                path: songs.to_string_lossy().into_owned(),
                format: None,
            })
            .await
        }
    });
    wait_for("the import's row", || {
        panel.get_library_imports().row_count() == 1
    });
    let row = panel.get_library_imports().row_data(0).unwrap();
    panel.invoke_cancel_import(row.job);
    assert_eq!(panel.get_library_imports().row_count(), 0, "at once");
    // The window goes on running, which is what sends the stop.
    wait_for("the import to stop", || import.is_finished());
    let receipt = runtime.block_on(import).unwrap().unwrap();
    assert!(
        receipt
            .events
            .iter()
            .any(|event| matches!(event, Event::LibraryImported { stopped: true, .. })),
        "it was stopped too"
    );
    pump(300);
    assert_eq!(panel.get_library_imports().row_count(), 0, "and for good");
    drop(operator);
}
