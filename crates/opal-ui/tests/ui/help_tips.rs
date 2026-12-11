//! Help tips: Settings' help buttons carry their help as the accessible
//! description, open a teaching tip, close it on Escape, and keep only one
//! open at a time.

use std::path::PathBuf;
use std::time::Duration;

use i_slint_backend_testing::ElementHandle;
use opal_core::CoreBuilder;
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

pub(super) fn help_tips_open_close_and_describe() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let cache = TempDir::new("help-tips-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    operator.dev_dialog("settings-songs");
    pump(300);

    let tips = || ElementHandle::find_by_accessible_label(window, "Close help").count();
    // The help buttons on Songs (the Help menu shares the name).
    let buttons: Vec<_> = ElementHandle::find_by_accessible_label(window, "Help")
        .filter(|button| {
            button
                .accessible_description()
                .is_some_and(|help| !help.is_empty())
        })
        .collect();
    assert!(
        buttons.len() >= 2,
        "help buttons on Songs: {}",
        buttons.len()
    );
    assert_eq!(tips(), 0);

    // Opening one shows its tip; Escape closes it.
    buttons[0].invoke_accessible_default_action();
    pump(50);
    assert_eq!(tips(), 1);
    window.window().dispatch_event(WindowEvent::KeyPressed {
        text: Key::Escape.into(),
    });
    window.window().dispatch_event(WindowEvent::KeyReleased {
        text: Key::Escape.into(),
    });
    pump(50);
    assert_eq!(tips(), 0);

    // Opening another closes the first.
    buttons[0].invoke_accessible_default_action();
    pump(50);
    buttons[1].invoke_accessible_default_action();
    pump(50);
    assert_eq!(tips(), 1);
}
