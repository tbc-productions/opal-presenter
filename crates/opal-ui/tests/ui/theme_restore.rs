//! The theme editor's restore buttons, against a real core and library: a
//! new plain theme has nothing to restore; changing its words' font and
//! shadow shows those groups' buttons; restoring the shadow
//! (`theme.reset_group`) puts back only the shadow, as a new theme has it,
//! in one step that Undo takes back.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use opal_api::{CreateLibrary, Event, NewTheme, OpenEditor};
use opal_core::CoreBuilder;
use opal_ui::ThemeEditorModel;
use opal_ui::operator::Operator;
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
            start.elapsed() < Duration::from_secs(20),
            "timed out: {what}"
        );
        pump(20);
    }
}

fn has(list: &str, key: &str) -> bool {
    list.contains(&format!(",{key},"))
}

pub(super) fn restoring_a_theme_group_puts_back_only_that_group() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("theme-restore");
    let cache = TempDir::new("theme-restore-cache");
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
        .block_on(core.dispatch(NewTheme {
            title: "Harbour".into(),
            starter: None,
        }))
        .unwrap();
    let id = added
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("a theme was added");

    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    runtime
        .block_on(core.dispatch(OpenEditor {
            id: id.clone(),
            entry: None,
        }))
        .unwrap();
    wait_for("the editor window", || operator.editor_window().is_some());
    let editor_window = operator.editor_window().unwrap().clone_strong();
    let model = editor_window.global::<ThemeEditorModel<'_>>();
    wait_for("the text controls", || model.get_has_text());
    assert_eq!(
        model.get_changed_groups(),
        ",",
        "a new theme is as it starts"
    );

    // The words' size and shadow changed.
    model.invoke_text_number("size".into(), 80.0, true);
    model.invoke_text_number("shadow-x".into(), 12.0, true);
    wait_for("the changes", || {
        let changed = model.get_changed_groups();
        has(&changed, "font") && has(&changed, "shadow")
    });
    assert!(!has(&model.get_changed_groups(), "paragraph"));

    // Restoring the shadow leaves the size.
    model.invoke_reset_group("shadow".into());
    wait_for("the shadow restored", || {
        !has(&model.get_changed_groups(), "shadow")
    });
    assert!(has(&model.get_changed_groups(), "font"));
    assert!((model.get_text().size - 80.0).abs() < 0.5);

    // One step for Undo, and Redo restores it again.
    assert!(operator.editor_undo(false));
    wait_for("the shadow back", || {
        has(&model.get_changed_groups(), "shadow")
    });
    assert!((model.get_text().shadow_x - 12.0).abs() < 0.1);
    assert!(operator.editor_undo(true));
    wait_for("the shadow restored again", || {
        !has(&model.get_changed_groups(), "shadow")
    });

    // The Font group goes back to a new theme's size.
    model.invoke_reset_group("font".into());
    wait_for("the font restored", || model.get_changed_groups() == ",");
}
