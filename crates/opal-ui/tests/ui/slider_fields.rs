//! A slider with a number (`SliderField`): a video's volume in its details,
//! moved by its slider to the minimum and the maximum, then typed in its
//! field. Both halves show the same value every time.
//!
//! Out of date, so skipped: a video now opens in the small details dialog,
//! not the editor window this waits for. Run it with `cargo test -p opal-ui
//! --test ui -- --ignored slider_fields`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use opal_api::{CreateLibrary, Event, OpenEditor, SaveItem};
use opal_core::CoreBuilder;
use opal_ui::operator::Operator;
use serde_json::Value;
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
            "timed out waiting for {what}"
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

fn number(element: &ElementHandle) -> f32 {
    element
        .accessible_value()
        .and_then(|value| value.parse().ok())
        .unwrap_or(f32::NAN)
}

pub(super) fn slider_and_number_agree() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("slider-fields");
    let cache = TempDir::new("slider-fields-cache");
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
            item: example("sunrise-loop.opal"),
        }))
        .unwrap();
    let id = saved
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("the video was added");

    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    runtime
        .block_on(core.dispatch(OpenEditor { id, entry: None }))
        .unwrap();
    wait_for("the editor window", || operator.editor_window().is_some());
    let editor = operator.editor_window().unwrap().clone_strong();

    let find = |role: AccessibleRole| {
        ElementHandle::find_by_accessible_label(&editor, "Volume")
            .find(|element| element.accessible_role() == Some(role))
    };
    wait_for("the media details", || {
        find(AccessibleRole::Slider).is_some() && find(AccessibleRole::Spinbox).is_some()
    });
    let slider = find(AccessibleRole::Slider).unwrap();
    let field = find(AccessibleRole::Spinbox).unwrap();
    let minimum = slider.accessible_value_minimum().unwrap();
    let maximum = slider.accessible_value_maximum().unwrap();
    assert_eq!(field.accessible_value_minimum(), Some(minimum));
    assert_eq!(field.accessible_value_maximum(), Some(maximum));

    let agree = |expected: f32| {
        wait_for(&format!("both at {expected}"), || {
            (number(&slider) - expected).abs() < 0.01 && (number(&field) - expected).abs() < 0.01
        });
    };

    // The slider to each end: the number follows.
    slider.set_accessible_value(maximum.to_string());
    agree(maximum);
    slider.set_accessible_value(minimum.to_string());
    agree(minimum);

    // A typed value in the middle: the slider follows.
    field.set_accessible_value("37");
    agree(37.0);

    // Typed beyond the range: both stop at its end.
    field.set_accessible_value("500");
    agree(maximum);
}
