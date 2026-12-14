//! Print service on a short window: the page and the options shrink (the
//! options scroll), so Save PDF…, Cancel and Print… stay in view.

use std::path::PathBuf;
use std::time::Duration;

use i_slint_backend_testing::ElementHandle;
use opal_core::CoreBuilder;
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

pub(super) fn the_print_buttons_stay_in_view_on_a_short_window() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let cache = TempDir::new("print-dialog-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    for (width, height) in [(1100.0, 600.0), (1366.0, 700.0), (1920.0, 1040.0)] {
        window
            .window()
            .set_size(slint::LogicalSize::new(width, height));
        // As with the pages drawn: this test's core makes no PDF files,
        // so the dialog is opened as the preview would leave it.
        let print = window.global::<opal_ui::PrintModel<'_>>();
        print.set_unavailable(false);
        print.set_open(true);
        pump(300);
        for label in ["Save PDF…", "Cancel", "Print…"] {
            let found: Vec<_> = ElementHandle::find_by_accessible_label(window, label)
                .filter(|button| button.size().height > 0.0)
                .collect();
            assert!(!found.is_empty(), "{label} at {width}×{height}");
            for button in found {
                let top = button.absolute_position().y;
                let bottom = top + button.size().height;
                assert!(
                    top >= 0.0 && bottom <= height,
                    "{label} is out of view at {width}×{height}: {top}–{bottom}"
                );
            }
        }
        print.set_open(false);
        pump(100);
    }
}
