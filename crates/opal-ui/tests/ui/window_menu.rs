//! The menu bar: the Window menu lists Opal's open windows, ticks the one
//! in front and brings the one chosen to the front; Edit › Undo and Redo
//! act on a text field's typing while it has the keyboard.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use opal_core::CoreBuilder;
use opal_ui::operator::{Operator, OutputWindow, OutputWindows};
use opal_ui::{MainMenu, PaletteModel};
use slint::{ComponentHandle, Model};

/// Runs the event loop for a moment, so timers run.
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

pub(super) fn the_window_and_edit_menus() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let core = CoreBuilder::new().spawn_on(runtime.handle());
    let operator = Operator::new(core, opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();

    // Two output windows: the audience screen, which has the keyboard, and
    // a second screen.
    let front = Rc::new(Cell::new(1_u32));
    let raised = Rc::new(RefCell::new(Vec::new()));
    let list_front = front.clone();
    let raised_into = raised.clone();
    operator.set_output_windows(OutputWindows {
        list: Box::new(move || {
            vec![
                OutputWindow {
                    output: opal_api::OutputId::main(),
                    key: 1,
                    front: list_front.get() == 1,
                },
                OutputWindow {
                    output: opal_api::OutputId::new("screen-2"),
                    key: 2,
                    front: list_front.get() == 2,
                },
            ]
        }),
        bring_to_front: Box::new(move |key| raised_into.borrow_mut().push(key)),
    });

    let menu = operator.window().global::<MainMenu<'_>>();
    let entries = || {
        let windows = menu.get_windows();
        (0..windows.row_count())
            .filter_map(|row| windows.row_data(row))
            .map(|entry| (entry.title.to_string(), entry.front))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        entries(),
        vec![
            ("Opal Presenter".to_owned(), false),
            ("Audience screen".to_owned(), true),
            ("Screen screen-2".to_owned(), false),
        ]
    );

    // The tick follows the window in front.
    front.set(2);
    pump(400);
    assert!(!entries()[1].1);
    assert!(entries()[2].1);

    // Choosing the audience screen brings it to the front.
    menu.invoke_window_chosen(1);
    assert_eq!(*raised.borrow(), vec![1]);

    // Edit › Undo while typing in a field (the command palette's) undoes
    // the typing; Redo puts it back. Windows CI never
    // delivers typed keys to a test window's field, so this part runs on
    // macOS and Linux only; on Windows it is checked by hand.
    if cfg!(windows) {
        return;
    }
    let window = operator.window();
    assert!(!window.get_text_focused());
    menu.invoke_chosen("view.search".into());
    pump(100);
    let palette = window.global::<PaletteModel<'_>>();
    assert!(palette.get_open());
    // Keys only reach a field in the active window, and a test window
    // isn't always the active one (it isn't on Windows CI), so
    // say it is and wait for the palette's field to take the keyboard.
    window
        .window()
        .dispatch_event(slint::platform::WindowEvent::WindowActiveChanged(true));
    for _ in 0..20 {
        if window.get_text_focused() {
            break;
        }
        pump(50);
    }
    for letter in ["a", "b", "c"] {
        type_key(window.window(), letter);
    }
    pump(50);
    assert_eq!(palette.get_text(), "abc");
    assert!(
        window.get_text_focused(),
        "the palette's field has the keyboard"
    );
    menu.invoke_chosen("edit.undo".into());
    pump(50);
    assert_eq!(palette.get_text(), "");
    menu.invoke_chosen("edit.redo".into());
    pump(50);
    assert_eq!(palette.get_text(), "abc");
}

fn type_key(window: &slint::Window, text: &str) {
    use slint::platform::WindowEvent;
    window.dispatch_event(WindowEvent::KeyPressed { text: text.into() });
    window.dispatch_event(WindowEvent::KeyReleased { text: text.into() });
}
