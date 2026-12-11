//! The words page of the song editor: the ribbon above, and under it the
//! words and the slide side by side with a divider between them, wide or
//! narrow.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use i_slint_backend_testing::ElementHandle;
use opal_api::{AddSongFromText, CreateLibrary, Event, OpenEditor};
use opal_core::CoreBuilder;
use opal_ui::operator::Operator;
use opal_ui::{EditorModel, EditorSplits};
use slint::ComponentHandle;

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

/// The one element with this accessible label, and where it starts.
fn the(window: &impl ComponentHandle, label: &str) -> (ElementHandle, f32) {
    let found: Vec<_> = ElementHandle::find_by_accessible_label(window, label).collect();
    assert_eq!(found.len(), 1, "one {label}");
    let element = found.into_iter().next().unwrap();
    let x = element.absolute_position().x;
    (element, x)
}

pub(super) fn the_words_page_has_the_words_beside_the_slide_under_the_ribbon() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("words-columns");
    let cache = TempDir::new("words-columns-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    runtime
        .block_on(core.dispatch(CreateLibrary {
            path: dir.0.join("Library").to_string_lossy().into_owned(),
            name: "Church".into(),
        }))
        .unwrap();
    let added = runtime
        .block_on(core.dispatch(AddSongFromText {
            text: "Verse 1\nAmber river morning\n\nChorus\nSilver window open".into(),
            title: Some("Sample".into()),
        }))
        .unwrap();
    let id = added
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("a song was added");

    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    runtime
        .block_on(core.dispatch(OpenEditor { id, entry: None }))
        .unwrap();
    wait_for("the editor window", || operator.editor_window().is_some());
    let editor_window = operator.editor_window().unwrap().clone_strong();
    let editor = editor_window.global::<EditorModel<'_>>();
    wait_for("the words page", || {
        editor.get_open() && editor.get_tab() == 1
    });
    let words_label = editor.get_words_width_label().to_string();
    let slide_label = editor.get_slide_picture_label().to_string();
    let ribbon_label = editor.get_ribbon().ribbon.to_string();

    // Wide: the words, the divider, then the slide, left to right, under
    // the ribbon.
    editor_window
        .window()
        .set_size(slint::LogicalSize::new(1440.0, 900.0));
    pump(100);
    let (words_divider, words_x) = the(&editor_window, &words_label);
    let (slide, slide_x) = the(&editor_window, &slide_label);
    let (ribbon, _) = the(&editor_window, &ribbon_label);
    assert!(
        words_x < slide_x,
        "words divider {words_x}, slide {slide_x}"
    );
    assert!(
        ribbon.absolute_position().y < slide.absolute_position().y,
        "the ribbon is above the slide"
    );

    // The divider beside the words moves, and is remembered.
    let splits = editor_window.global::<EditorSplits<'_>>();
    assert!(splits.get_words() < 1.0, "at its starting width");
    words_divider.invoke_accessible_increment_action();
    pump(50);
    assert!(
        (splits.get_words() - 536.0).abs() < 0.5,
        "{}",
        splits.get_words()
    );
    wait_for("the width remembered", || {
        runtime
            .block_on(core.ask(opal_api::GetSettings {}))
            .unwrap()
            .editor_splits
            .get(&opal_api::EditorSplit::Words)
            == Some(&536)
    });

    // Narrow: still side by side, the slide smaller.
    editor_window
        .window()
        .set_size(slint::LogicalSize::new(820.0, 640.0));
    pump(100);
    let (_, words_x) = the(&editor_window, &words_label);
    let (_, slide_x) = the(&editor_window, &slide_label);
    assert!(
        words_x < slide_x,
        "words divider {words_x}, slide {slide_x}"
    );
}
