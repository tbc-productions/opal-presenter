//! The slide keys follow the panel clicked: after clicking a slide in
//! Preview, Down moves Preview and not Live, and after clicking one in
//! Live, Down moves Live and not Preview, even when the service list had
//! the keyboard before the click.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use opal_api::{LoadSlides, NewService, PreviewItem};
use opal_core::CoreBuilder;
use opal_ui::operator::Operator;
use opal_ui::{LiveModel, PreviewModel, ServiceModel, SlideRow};
use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, Model, ModelRc};

/// Runs the event loop for a moment, so spawned work and timers run.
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

/// Pumps the event loop until `done`, or fails after a few seconds.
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

/// The chosen row of a panel's slides.
fn chosen(rows: &ModelRc<SlideRow>) -> Option<usize> {
    (0..rows.row_count()).find(|&i| rows.row_data(i).is_some_and(|row| row.live))
}

fn press(window: &slint::Window, key: slint::platform::Key) {
    let text: slint::SharedString = key.into();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
}

fn click(window: &slint::Window, position: slint::LogicalPosition) {
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
}

pub(super) fn the_slide_keys_move_the_panel_clicked() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let core = CoreBuilder::new().spawn_on(runtime.handle());
    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    let live = window.global::<LiveModel<'_>>();
    let preview = window.global::<PreviewModel<'_>>();
    let service = window.global::<ServiceModel<'_>>();

    // Three plain slides live, a song in Preview, and a service whose list
    // has the keyboard.
    let song =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../schemas/examples/amazing-grace.opal");
    runtime
        .block_on(core.dispatch(NewService {
            title: Some("Morning".into()),
            date: None,
        }))
        .unwrap();
    runtime
        .block_on(core.dispatch(LoadSlides {
            slides: vec!["One".into(), "Two".into(), "Three".into()],
        }))
        .unwrap();
    let previewed = runtime.block_on(core.dispatch(PreviewItem {
        path: song.to_string_lossy().into_owned(),
        variation: None,
        languages: None,
    }));
    previewed.unwrap();
    wait_for("the slides", || {
        live.get_slides().row_count() == 3 && preview.get_slides().row_count() >= 3
    });
    wait_for("the service", || service.get_open());
    window
        .window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    let take_service_keys = || {
        service.set_keys_requests(service.get_keys_requests().wrapping_add(1));
        wait_for("the service list to have the keyboard", || {
            service.get_has_keys()
        });
        assert!(live.get_keys_elsewhere());
    };
    take_service_keys();

    // Where the first slide of each panel is, in the default layout at
    // this size: Service, then Preview, then Live, side by side, each
    // panel's slides under its title row.
    window
        .window()
        .set_size(slint::LogicalSize::new(1400.0, 816.0));
    pump(100);
    let preview_row = slint::LogicalPosition::new(690.0, 100.0);
    let live_row = slint::LogicalPosition::new(1160.0, 100.0);

    // Click Preview's first slide, then Down: Preview moves, Live doesn't.
    click(window.window(), preview_row);
    wait_for("Preview to have the keys", || {
        !live.get_keys_elsewhere() && live.get_preview_active()
    });
    assert_eq!(chosen(&preview.get_slides()), Some(0));
    assert_eq!(chosen(&live.get_slides()), Some(0));
    // Windows CI never delivers typed keys to a test
    // window, so the keys are checked on macOS and Linux only.
    if cfg!(windows) {
        return;
    }
    press(window.window(), slint::platform::Key::DownArrow);
    wait_for("Preview's second slide", || {
        chosen(&preview.get_slides()) == Some(1)
    });
    pump(100);
    assert_eq!(chosen(&live.get_slides()), Some(0), "Live stays");

    // And the reverse: with the service list holding the keys again,
    // click Live's first slide, then Down.
    take_service_keys();
    click(window.window(), live_row);
    wait_for("Live to have the keys", || {
        !live.get_keys_elsewhere() && !live.get_preview_active()
    });
    press(window.window(), slint::platform::Key::DownArrow);
    wait_for("Live's second slide", || {
        chosen(&live.get_slides()) == Some(1)
    });
    pump(100);
    assert_eq!(chosen(&preview.get_slides()), Some(1), "Preview stays");

    // Page Down and Right move the same panel; Up goes back.
    press(window.window(), slint::platform::Key::PageDown);
    wait_for("Live's third slide", || {
        chosen(&live.get_slides()) == Some(2)
    });
    press(window.window(), slint::platform::Key::UpArrow);
    wait_for("back to Live's second", || {
        chosen(&live.get_slides()) == Some(1)
    });
    assert_eq!(chosen(&preview.get_slides()), Some(1), "Preview stays");
}
