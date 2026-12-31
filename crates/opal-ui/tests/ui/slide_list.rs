//! The slide lists of Preview and Live: a slide with more lines than its row
//! shows stays inside the row, clear of the slides above and below.

use std::time::{Duration, Instant};

use i_slint_backend_testing::{AccessibleRole, ElementHandle};
use opal_api::LoadSlides;
use opal_core::CoreBuilder;
use opal_ui::LiveModel;
use opal_ui::operator::Operator;
use slint::{ComponentHandle, Model};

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

/// The top and bottom of the one element with this label and role.
fn span(window: &impl ComponentHandle, label: &str, role: AccessibleRole) -> (f32, f32) {
    let found: Vec<_> = ElementHandle::find_by_accessible_label(window, label)
        .filter(|element| element.accessible_role() == Some(role))
        .collect();
    assert_eq!(found.len(), 1, "one {role:?} {label:?}");
    let top = found[0].absolute_position().y;
    (top, top + found[0].size().height)
}

pub(super) fn long_slides_stay_inside_their_rows() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let core = CoreBuilder::new().spawn_on(runtime.handle());
    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    window
        .window()
        .set_size(slint::LogicalSize::new(1400.0, 816.0));

    let long = |name: &str| {
        (1..=7)
            .map(|line| format!("{name} {line}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let slides = [long("First"), long("Second"), "Short".to_owned()];
    runtime
        .block_on(core.dispatch(LoadSlides {
            slides: slides.to_vec(),
        }))
        .unwrap();
    let live = window.global::<LiveModel<'_>>();
    let start = Instant::now();
    while live.get_slides().row_count() != 3 {
        assert!(start.elapsed() < Duration::from_secs(10), "no slides");
        pump(20);
    }
    pump(100);

    for (index, words) in slides.iter().enumerate() {
        let row = span(
            window,
            &format!("{} {words}", index + 1),
            AccessibleRole::ListItem,
        );
        let text = span(window, words, AccessibleRole::Text);
        assert!(
            text.0 >= row.0 && text.1 <= row.1,
            "slide {}: words {text:?} outside row {row:?}",
            index + 1
        );
    }
}
