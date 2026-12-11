//! Items without an editor of their own (here a web page) open in the small
//! details dialog through `editor.open`, never in the editor window: Escape
//! cancels it, and Save writes the new title and closes it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use opal_api::{CreateLibrary, Event, GetEditorState, GetItem, OpenEditor, SaveItem};
use opal_core::CoreBuilder;
use opal_ui::ItemDetailsModel;
use opal_ui::operator::Operator;
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};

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

pub(super) fn a_web_page_opens_in_the_details_dialog() {
    // Typed keys don't reach the testing backend's window on Windows.
    if cfg!(windows) {
        return;
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("item-details");
    let cache = TempDir::new("item-details-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    runtime
        .block_on(core.dispatch(CreateLibrary {
            path: dir.0.join("Library").to_string_lossy().into_owned(),
            name: "Church".into(),
        }))
        .unwrap();
    let saved = runtime
        .block_on(core.dispatch(SaveItem {
            item: serde_json::json!({
                "kind": "web",
                "title": "Notices",
                "content": {"url": "https://example.com/notices"}
            }),
        }))
        .unwrap();
    let id = saved
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();

    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    let details = window.global::<ItemDetailsModel<'_>>();
    let open = |runtime: &tokio::runtime::Runtime| {
        runtime
            .block_on(core.dispatch(OpenEditor {
                id: id.clone(),
                entry: None,
            }))
            .unwrap();
    };

    // Edit opens the dialog, not the editor window, with what Opal knows.
    open(&runtime);
    wait_for("the details dialog", || details.get_open());
    assert!(operator.editor_window().is_none());
    assert_eq!(details.get_kind(), "web");
    assert_eq!(details.get_title(), "Notices");
    assert_eq!(details.get_facts(), "https://example.com/notices");
    assert!(!details.get_can_show_in_folder());
    assert!(!details.get_can_save());

    // A change can be saved; Escape throws it away and closes.
    details.invoke_title_edited("Notices this week".into());
    pump(20);
    assert!(details.get_can_save());
    window.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    window.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Escape.into(),
    });
    wait_for("Escape to close it", || !details.get_open());
    let editor = runtime.block_on(core.ask(GetEditorState {})).unwrap();
    assert_eq!(editor.id, None);
    let title = || {
        runtime
            .block_on(core.ask(GetItem { id: id.clone() }))
            .unwrap()
            .item["title"]
            .clone()
    };
    assert_eq!(title(), "Notices");

    // Save writes the title and closes.
    open(&runtime);
    wait_for("the dialog again", || details.get_open());
    details.invoke_title_edited("Notices this week".into());
    pump(20);
    details.invoke_saved();
    wait_for("Save to close it", || !details.get_open());
    assert_eq!(title(), "Notices this week");
}
