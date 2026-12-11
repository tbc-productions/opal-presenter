//! The footer template in Settings: it shows the template in use (Opal's
//! standard one, written out, to begin with), Reset to default is only
//! offered once it has been changed, and Undo takes back a reset in one
//! step.

use std::path::PathBuf;
use std::time::Duration;

use i_slint_backend_testing::ElementHandle;
use opal_core::CoreBuilder;
use opal_ui::operator::Operator;
use opal_ui::{ConfirmModel, SettingsModel};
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

pub(super) fn the_footer_field_holds_the_template_and_resets() {
    if cfg!(windows) {
        // Windows CI can't deliver typed keys to a test window.
        return;
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let cache = TempDir::new("footer-template-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    operator.dev_dialog("settings-songs");
    pump(300);

    let model = window.global::<SettingsModel<'_>>();
    let standard = model.get_footer_standard().to_string();
    assert!(standard.contains("{title}"), "{standard}");
    // The field holds Opal's template, written out.
    assert_eq!(model.get_footer().as_str(), standard);
    let reset = || {
        ElementHandle::find_by_accessible_label(window, "Reset to default")
            .next()
            .expect("the reset button")
    };
    assert_eq!(reset().accessible_enabled(), Some(false));

    // A field's pill types it at the end, which changes the template and
    // offers the reset.
    ElementHandle::find_by_accessible_label(window, "Music by")
        .next()
        .expect("the Music by pill")
        .invoke_accessible_default_action();
    pump(50);
    let edited = model.get_footer().to_string();
    assert_ne!(edited, standard);
    assert!(edited.ends_with(" {music}"), "{edited}");
    assert_eq!(reset().accessible_enabled(), Some(true));

    // Reset asks first, then puts the standard template back and is
    // disabled again.
    reset().invoke_accessible_default_action();
    pump(50);
    let confirm = window.global::<ConfirmModel<'_>>();
    assert!(confirm.get_open(), "Reset asks first");
    confirm.invoke_accepted();
    pump(50);
    assert_eq!(model.get_footer().as_str(), standard);
    assert_eq!(reset().accessible_enabled(), Some(false));

    // One Undo takes the reset back; one Redo does it again.
    let shortcut = |key: &str, shift: bool| {
        let w = window.window();
        w.dispatch_event(WindowEvent::KeyPressed {
            text: Key::Control.into(),
        });
        if shift {
            w.dispatch_event(WindowEvent::KeyPressed {
                text: Key::Shift.into(),
            });
        }
        w.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        w.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        if shift {
            w.dispatch_event(WindowEvent::KeyReleased {
                text: Key::Shift.into(),
            });
        }
        w.dispatch_event(WindowEvent::KeyReleased {
            text: Key::Control.into(),
        });
        pump(50);
    };
    shortcut("z", false);
    assert_eq!(model.get_footer().as_str(), edited);
    shortcut("z", true);
    assert_eq!(model.get_footer().as_str(), standard);
}
