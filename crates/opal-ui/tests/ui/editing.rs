//! The Library panel and the editor window against a real core and
//! library: open an item, type in its lyric sheet and verse order, format
//! words, save, undo and close, all through their own callbacks.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use opal_api::{CreateLibrary, Event, GetItem, OpenEditor, SaveItem, Undo};
use opal_core::{CoreBuilder, CoreHandle};
use opal_ui::operator::Operator;
use opal_ui::{EditorModel, LibraryModel, WordsBox};
use serde_json::Value;
use slint::{ComponentHandle, Model};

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

fn added_id(events: &[Event]) -> String {
    events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("an item was added")
}

fn example(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schemas/examples")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn item(core: &CoreHandle, runtime: &tokio::runtime::Runtime, id: &str) -> Value {
    runtime
        .block_on(core.ask(GetItem { id: id.into() }))
        .unwrap()
        .item
}

/// A colour picker's eyedropper takes a colour from the slide: the
/// picker shows the colour under the pointer, a click takes it and opens
/// the flyout again, and a click of the other button gives up.
fn sample_a_colour(editor_window: &opal_ui::EditorWindow) {
    use i_slint_backend_testing::ElementHandle;
    use slint::platform::{PointerEventButton, WindowEvent};

    let editor = editor_window.global::<EditorModel<'_>>();
    let window = editor_window.window();
    // A slide of two colours, left and right, and words to colour.
    let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &[255, 0, 0, 255, 0, 0, 255, 255],
        2,
        1,
    );
    // Shown afresh before each look at it: the editor draws the song's
    // own slide over it whenever the words change.
    let paint = || {
        editor.set_slide_picture(slint::Image::from_rgba8(pixels.clone()));
        editor.set_has_slide_picture(true);
    };
    paint();
    editor.set_can_format(true);
    pump(50);
    let centre = |element: &ElementHandle| {
        let (at, size) = (element.absolute_position(), element.size());
        slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0)
    };
    let click = |position: slint::LogicalPosition, button: PointerEventButton| {
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        pump(100);
    };
    let picker = || {
        ElementHandle::find_by_element_type_name(editor_window, "SlidePicker")
            .next()
            .expect("the text colour picker")
    };
    let shown = || picker().accessible_label().unwrap_or_default().to_string();
    let dropper = || {
        ElementHandle::find_by_accessible_label(editor_window, "Pick a colour from the slide")
            .next()
    };
    let slide = ElementHandle::find_by_accessible_label(editor_window, "Slide preview")
        .next()
        .expect("the slide");
    let (at, size) = (slide.absolute_position(), slide.size());
    let on_slide =
        |x: f32| slint::LogicalPosition::new(at.x + size.width * x, at.y + size.height / 2.0);

    // An element of the flyout says where it is in the flyout, which
    // opens 4px under the picker.
    let in_flyout = |element: &ElementHandle| {
        let (at, size) = (picker().absolute_position(), picker().size());
        let inside = centre(element);
        slint::LogicalPosition::new(at.x + inside.x, at.y + size.height + 4.0 + inside.y)
    };
    click(centre(&picker()), PointerEventButton::Left);
    click(
        in_flyout(&dropper().expect("the eyedropper")),
        PointerEventButton::Left,
    );
    assert!(editor.get_sampling());
    assert!(dropper().is_none(), "the flyout closes while sampling");
    // The picker shows the colour under the pointer, without taking it.
    paint();
    window.dispatch_event(WindowEvent::PointerMoved {
        position: on_slide(0.25),
    });
    pump(50);
    assert!(shown().ends_with("#ff0000"), "{}", shown());
    paint();
    window.dispatch_event(WindowEvent::PointerMoved {
        position: on_slide(0.75),
    });
    pump(50);
    assert!(shown().ends_with("#0000ff"), "{}", shown());
    // The other button gives up: the flyout is back, as it was.
    paint();
    click(on_slide(0.75), PointerEventButton::Right);
    assert!(!editor.get_sampling());
    assert!(dropper().is_some(), "the flyout opens again");
    // A click takes the colour, and the flyout opens again with it.
    click(in_flyout(&dropper().unwrap()), PointerEventButton::Left);
    paint();
    click(on_slide(0.25), PointerEventButton::Left);
    assert!(!editor.get_sampling());
    assert_eq!(editor.get_sample_taken(), "#ff0000");
    // Taking it changes the words, so the editor draws its own slide, or
    // none on a computer without a GPU: the eyedropper goes with it.
    wait_for("the flyout opens again", || {
        paint();
        dropper().is_some()
    });
    let hex = ElementHandle::find_by_accessible_label(editor_window, "Hex")
        .find_map(|field| field.accessible_value());
    assert_eq!(hex.as_deref(), Some("#ff0000"));
    // Escape puts back the colour the flyout opened with and closes it.
    window.dispatch_event(WindowEvent::KeyPressed {
        text: slint::platform::Key::Escape.into(),
    });
    window.dispatch_event(WindowEvent::KeyReleased {
        text: slint::platform::Key::Escape.into(),
    });
    pump(100);
    assert!(dropper().is_none());
    editor.set_has_slide_picture(false);
    editor.set_can_format(false);
    pump(50);
}

#[allow(
    clippy::too_many_lines,
    reason = "one walk through the editor, step by step"
)]
pub(super) fn editing_a_song_through_the_panels() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("editing");
    let cache = TempDir::new("editing-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    runtime
        .block_on(core.dispatch(CreateLibrary {
            path: dir.0.join("Library").to_string_lossy().into_owned(),
            name: "Church".into(),
        }))
        .unwrap();
    for style in ["emphasis.opal", "scripture-reference.opal"] {
        runtime
            .block_on(core.dispatch(SaveItem {
                item: example(style),
            }))
            .unwrap();
    }
    let saved = runtime
        .block_on(core.dispatch(SaveItem {
            item: example("amazing-grace.opal"),
        }))
        .unwrap();
    let id = added_id(&saved.events);

    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    let window = operator.window();
    let library = window.global::<LibraryModel<'_>>();

    // The Songs tab lists the song, and the Themes tab the styles.
    let rows = |tab: usize| {
        library
            .get_tabs()
            .row_data(tab)
            .map_or(0, |state| state.rows.row_count())
    };
    wait_for("the library's tabs", || rows(0) == 1 && rows(3) == 2);

    // Opening the song (as Edit in the library does) opens the editor's
    // window, on the words.
    runtime
        .block_on(core.dispatch(OpenEditor {
            id: id.clone(),
            entry: None,
        }))
        .unwrap();
    wait_for("the editor window", || operator.editor_window().is_some());
    let editor_window = operator.editor_window().unwrap().clone_strong();
    let editor = editor_window.global::<EditorModel<'_>>();
    wait_for("the editor", || {
        editor.get_open() && editor.get_heading() == "Amazing Grace"
    });
    assert_eq!(editor.get_tab(), 1);
    assert_eq!(
        editor.get_window_title(),
        "Amazing Grace \u{2013} Opal Presenter"
    );
    let sheet = editor.get_words_text().to_string();
    assert!(sheet.starts_with("Verse 1\nAmazing [G]grace"), "{sheet}");
    // Each line of the sheet knows its section, the heading too; the
    // cursor starts in the first section.
    assert_eq!(editor.get_current_section(), 0);
    assert_eq!(editor.get_section_heading(), "Verse 1");
    assert!(!editor.get_can_save());
    sample_a_colour(&editor_window);
    // Each heading has its section's band, on its line, once the words
    // are shown (the testing backend makes the box when it is looked at).
    let boxes = editor_window.global::<WordsBox<'_>>();
    wait_for("the words laid out", || {
        let _ =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&editor_window, "")
                .count();
        boxes.get_bands().row_count() == 2
    });
    let bands: Vec<_> = boxes.get_bands().iter().collect();
    assert_eq!(bands[0].colour, 0, "{bands:?}");
    assert!(
        bands[0].y.abs() < 0.01 && bands[0].height > 10.0,
        "{bands:?}"
    );
    assert!(bands[1].y > bands[0].y + bands[0].height, "{bands:?}");

    // The default arrangement's order, typed.
    assert_eq!(editor.get_verse_order(), "V1 V2");
    // A tag that names no section is an error, and the song can't be
    // saved until it is put right.
    editor.invoke_verse_order_edited(-1, "V2 X9".into());
    assert_eq!(
        editor.get_verse_order_message(),
        "Unknown section \u{201c}X9\u{201d}. Use one of: V1, V2."
    );
    assert_eq!(editor.get_verse_order_level(), 2);
    assert!(!editor.get_can_save());
    editor.invoke_verse_order_edited(-1, "V2".into());
    assert_eq!(
        editor.get_verse_order_message(),
        "Not in the verse order: V1."
    );
    assert_eq!(editor.get_verse_order_level(), 1);
    editor.invoke_verse_order_edited(-1, "v1 v2".into());
    assert_eq!(editor.get_verse_order_message(), "");
    assert!(!editor.get_can_save(), "the same order as before");

    // Typing a new chorus.
    let typed = sheet.replace(
        "\n\nVerse 2",
        "\n\nChorus\nMy chains are gone, I've been set free\n\nVerse 2",
    );
    editor.set_words_text(typed.as_str().into());
    editor.invoke_sheet_edited(0, typed.as_str().into());
    assert!(editor.get_can_save());
    assert_eq!(editor.get_order_tags().row_count(), 3);

    // Save writes the whole item, then closes the window.
    editor.invoke_save();
    // The window hides before the core hears the editor closed, and only
    // then does the editor's `open` clear.
    wait_for("the save", || {
        operator.editor_window().is_none() && !editor.get_open()
    });
    let file = item(&core, &runtime, &id);
    assert_eq!(file["content"]["sections"][1]["id"], "c");
    assert_eq!(file["content"]["sections"][1]["type"], "chorus");

    // Undo puts the file back, and opening it again shows that.
    runtime.block_on(core.dispatch(Undo {})).unwrap();
    runtime
        .block_on(core.dispatch(OpenEditor {
            id: id.clone(),
            entry: None,
        }))
        .unwrap();
    wait_for("opening again", || {
        operator.editor_window().is_some() && editor.get_open()
    });
    wait_for("the undo", || editor.get_order_tags().row_count() == 2);
    assert!(!editor.get_has_changes());

    // Selecting "Twas" and making it bold.
    editor.invoke_tab_chosen(1);
    let sheet = editor.get_words_text().to_string();
    let start = i32::try_from(sheet.find("Twas").unwrap()).unwrap();
    editor.invoke_sheet_cursor(0, start, start + 4);
    editor.invoke_format(0, "bold".into());
    assert!(editor.get_can_save());
    assert_eq!(
        editor.get_words_text().to_string(),
        sheet,
        "formatting leaves the words alone"
    );
    // Undo takes the formatting away again, as it does typing, and Redo
    // puts it back.
    assert!(editor.get_can_undo() && !editor.get_can_redo());
    editor.invoke_undo();
    assert!(!editor.get_has_changes(), "the formatting is undone");
    assert!(!editor.get_can_undo() && editor.get_can_redo());
    let typed = sheet.replace("Twas", "It was");
    editor.set_words_text(typed.as_str().into());
    editor.invoke_sheet_edited(0, typed.as_str().into());
    assert!(
        !editor.get_can_redo(),
        "a new change forgets what was undone"
    );
    editor.invoke_undo();
    assert_eq!(editor.get_words_text().to_string(), sheet);
    assert!(!editor.get_has_changes(), "the typing is undone");
    editor.invoke_redo();
    assert_eq!(editor.get_words_text().to_string(), typed);
    editor.invoke_undo();
    editor.invoke_format(0, "bold".into());
    assert!(editor.get_can_save());
    // Cancel with changes asks first: keep editing keeps them, and Save
    // in the question saves them and closes.
    editor.invoke_cancel();
    assert!(editor.get_guard_open());
    editor.invoke_guard_chosen(2);
    assert!(!editor.get_guard_open());
    assert!(editor.get_has_changes());
    assert!(operator.editor_window().is_some());
    editor.invoke_cancel();
    editor.invoke_guard_chosen(0);
    wait_for("the second save", || operator.editor_window().is_none());
    let file = item(&core, &runtime, &id);
    let line = &file["content"]["sections"][1]["slides"][0][0];
    assert!(
        line.as_array().is_some_and(|runs| runs
            .iter()
            .any(|run| run["text"] == "Twas" && run["b"] == true)),
        "{line}"
    );

    // A problem stops saving, and says where it is.
    runtime
        .block_on(core.dispatch(OpenEditor {
            id: id.clone(),
            entry: None,
        }))
        .unwrap();
    wait_for("opening once more", || {
        operator.editor_window().is_some() && editor.get_open()
    });
    editor.invoke_tab_chosen(0);
    editor.invoke_title_edited("".into());
    assert!(!editor.get_can_save());
    assert!(editor.get_status_is_error());
    let issues: Vec<_> = editor.get_issues().iter().collect();
    assert!(
        issues.iter().any(|issue| issue.place == "Title"),
        "{issues:?}"
    );
    editor.invoke_title_edited("Amazing Grace".into());

    // Discarding changes closes, leaving the file as it was.
    editor.invoke_title_edited("Amazing Grace, again".into());
    editor.invoke_cancel();
    editor.invoke_guard_chosen(1);
    wait_for("closing", || operator.editor_window().is_none());
    assert_eq!(item(&core, &runtime, &id)["title"], "Amazing Grace");

    // Closing with no changes closes at once.
    runtime
        .block_on(core.dispatch(OpenEditor {
            id: id.clone(),
            entry: None,
        }))
        .unwrap();
    wait_for("opening to close", || {
        operator.editor_window().is_some() && editor.get_open()
    });
    editor.invoke_cancel();
    assert!(!editor.get_guard_open());
    wait_for("closing", || operator.editor_window().is_none());
    drop(operator);
}
