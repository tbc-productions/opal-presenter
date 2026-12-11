//! The words box of the editor: the words drawn with their formatting,
//! legible colours, and the keys, clicks and input methods worked out on
//! the box's own layout, against a real core and library.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use opal_api::{CreateLibrary, Event, OpenEditor, SaveItem};
use opal_core::CoreBuilder;
use opal_ui::operator::Operator;
use opal_ui::words::colour::{Rgb, TEXT_CONTRAST, contrast};
use opal_ui::{EditorModel, WordsBox, WordsPiece};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, Model, SharedString};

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

/// Pumps until `done`, looking through `window` each time so the testing
/// backend makes what is on show.
fn wait_for(window: &opal_ui::EditorWindow, what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    loop {
        let _ =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, "").count();
        if done() {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out: {what}"
        );
        pump(20);
    }
}

fn press(window: &slint::Window, text: impl Into<SharedString>) {
    let text = text.into();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
}

/// `key` with the modifier that moves to the ends of a line: Command on
/// macOS (Control, as Slint reports it); none elsewhere, where the key is
/// End.
fn line_end(window: &slint::Window) {
    if cfg!(target_vendor = "apple") {
        let control: SharedString = Key::Control.into();
        window.dispatch_event(WindowEvent::KeyPressed {
            text: control.clone(),
        });
        press(window, Key::RightArrow);
        window.dispatch_event(WindowEvent::KeyReleased { text: control });
    } else {
        press(window, Key::End);
    }
}

/// A made-up song with formatting.
fn song() -> serde_json::Value {
    serde_json::json!({
        "format": "opal-item",
        "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-5a1e5a1e0b0b",
        "kind": "song",
        "title": "Paper Boats",
        "created": "2026-12-01T09:00:00+11:00",
        "modified": "2026-12-01T09:00:00+11:00",
        "core": {},
        "metadata": {},
        "content": {"language": "en", "sections": [
            {"id": "v1", "type": "verse", "slides": [[
                [{"text": "Paper boats on the "}, {"text": "river", "b": true}, {"text": " bend"}],
                [{"text": "Seven "}, {"text": "kites", "i": true}, {"text": " over the hill"}]
            ]]},
            {"id": "c", "type": "chorus", "slides": [[
                [{"text": "Sing it "}, {"text": "over", "highlight": "#F5E030"}, {"text": " again"}],
                [{"text": "Chalk", "color": "#FFFFFF"}, {"text": " on the "}, {"text": "slate", "color": "#000000"}]
            ]]}
        ]}
    })
}

fn pieces(boxes: &WordsBox<'_>) -> Vec<WordsPiece> {
    boxes.get_pieces().iter().collect()
}

fn piece(boxes: &WordsBox<'_>, text: &str) -> WordsPiece {
    pieces(boxes)
        .into_iter()
        .find(|p| p.text.contains(text))
        .unwrap_or_else(|| panic!("no piece with {text}: {:?}", pieces(boxes)))
}

fn rgb(colour: slint::Color) -> Rgb {
    Rgb::from_rgb8(colour.red(), colour.green(), colour.blue())
}

#[allow(
    clippy::too_many_lines,
    reason = "one walk through the words box, step by step"
)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "offsets in a short song"
)]
pub(super) fn the_words_box_shows_formatting_and_types_as_before() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("words-box");
    let cache = TempDir::new("words-box-cache");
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
        .block_on(core.dispatch(SaveItem { item: song() }))
        .unwrap();
    let id = saved
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    runtime
        .block_on(core.dispatch(OpenEditor { id, entry: None }))
        .unwrap();
    let start = Instant::now();
    while operator.editor_window().is_none() {
        assert!(start.elapsed() < Duration::from_secs(10));
        pump(20);
    }
    let editor_window = operator.editor_window().unwrap().clone_strong();
    let editor = editor_window.global::<EditorModel<'_>>();
    let boxes = editor_window.global::<WordsBox<'_>>();
    wait_for(&editor_window, "the words laid out", || {
        editor.get_open() && boxes.get_where() == 0 && boxes.get_pieces().row_count() > 4
    });
    let text = || editor.get_words_text().to_string();
    assert!(text().starts_with("Verse 1\nPaper boats"), "{}", text());

    // Bold, italic, a highlight; colours kept legible on the box.
    assert_eq!(piece(&boxes, "river").weight, 700);
    assert!(piece(&boxes, "kites").italic);
    assert!(!piece(&boxes, "Paper").italic && piece(&boxes, "Paper").weight == 400);
    assert_eq!(boxes.get_highlights().row_count(), 1);
    let background = rgb(boxes.get_background());
    for word in ["Chalk", "slate", "Paper"] {
        let colour = rgb(piece(&boxes, word).colour);
        assert!(
            contrast(colour, background) >= TEXT_CONTRAST,
            "{word}: {colour:?} on {background:?}"
        );
    }
    // A piece starts where its first character's caret is.
    let river = piece(&boxes, "river");
    let paper = piece(&boxes, "Paper");
    assert!(river.x > paper.x && (river.y - paper.y).abs() < 2.0);

    // A click puts the cursor before the character under it; a second
    // click soon after chooses the word.
    let kites = piece(&boxes, "kites");
    let at = text().find("kites").unwrap();
    let (x, y) = (kites.x + 0.5, kites.y + kites.height / 2.0);
    let place = boxes.invoke_pointer(0, 0, x, y, false, 0, 0);
    assert!(place.handled);
    assert_eq!((place.anchor, place.cursor), (at as i32, at as i32));
    boxes.invoke_pointer(0, 2, x, y, false, place.anchor, place.cursor);
    let word = boxes.invoke_pointer(0, 0, x + 2.0, y, false, place.anchor, place.cursor);
    assert_eq!(
        (word.anchor, word.cursor),
        (at as i32, (at + "kites".len()) as i32)
    );
    // A drag after it goes by words: into the middle of "hill" (the end
    // of its piece, which is as wide as its words and one font size more),
    // which takes the whole word. A point near the piece's start would be
    // in the space before "over", whose width depends on the font.
    let hill = piece(&boxes, "over the hill");
    let into = hill.x + hill.width - hill.size - 8.0;
    let inside = boxes.invoke_hit(0, into, y) as usize;
    let word_start = text().find("hill").unwrap();
    assert!(
        inside > word_start && inside < word_start + "hill".len(),
        "the point should be inside \"hill\": {inside}"
    );
    let dragged = boxes.invoke_pointer(0, 1, into, y, false, word.anchor, word.cursor);
    assert_eq!(dragged.anchor, word.anchor);
    assert_eq!(
        dragged.cursor as usize,
        text().find("hill").unwrap() + "hill".len()
    );
    boxes.invoke_pointer(0, 2, x, y, false, dragged.anchor, dragged.cursor);
    // Three clicks choose the line (after a pause, so they don't count on
    // from the clicks before).
    std::thread::sleep(Duration::from_millis(800));
    let mut place = boxes.invoke_pointer(0, 0, x, y, false, 0, 0);
    for _ in 0..2 {
        boxes.invoke_pointer(0, 2, x, y, false, place.anchor, place.cursor);
        place = boxes.invoke_pointer(0, 0, x, y, false, place.anchor, place.cursor);
    }
    boxes.invoke_pointer(0, 2, x, y, false, place.anchor, place.cursor);
    let line = text().find("Seven").unwrap();
    assert_eq!(
        (place.anchor as usize, place.cursor as usize),
        (line, text().find("hill").unwrap() + 4)
    );
    // Shift and a click keeps the anchor.
    let shifted = boxes.invoke_pointer(
        0,
        0,
        paper.x + 1.0,
        paper.y + 4.0,
        true,
        at as i32,
        at as i32,
    );
    assert_eq!(shifted.anchor, at as i32);
    assert!(shifted.cursor < at as i32);
    boxes.invoke_pointer(
        0,
        2,
        paper.x,
        paper.y,
        false,
        shifted.anchor,
        shifted.cursor,
    );
    // The selection is drawn from the same layout.
    boxes.invoke_moved(0, word.anchor, word.cursor);
    assert_eq!(boxes.get_selection().row_count(), 1);
    let part = boxes.get_selection().row_data(0).unwrap();
    assert!((part.x - kites.x).abs() < 0.01);

    // Text being composed with an input method shows at the cursor,
    // underlined, and what follows moves over.
    let lines = boxes.get_lines().row_count();
    boxes.invoke_moved(0, at as i32, at as i32);
    boxes.invoke_composing(0, "´".into());
    assert!(pieces(&boxes).iter().any(|p| p.text == "´"));
    assert_eq!(boxes.get_lines().row_count(), lines + 1);
    assert!(piece(&boxes, "kites").x > kites.x);
    boxes.invoke_composing(0, "".into());
    assert!((piece(&boxes, "kites").x - kites.x).abs() < 0.01);

    // The rest types into the box, which Windows CI can't do.
    if cfg!(windows) {
        return;
    }
    let window = editor_window.window();
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    let jump = |offset: usize| {
        editor.set_jump_offset(offset as i32);
        editor.set_jump_request(editor.get_jump_request() + 1);
        pump(20);
    };

    // Typing inside a bold word: the letter is bold too, and the piece
    // grows.
    jump(text().find("river").unwrap() + 2);
    press(window, "x");
    wait_for(&editor_window, "typed in the bold word", || {
        text().contains("rixver") && pieces(&boxes).iter().any(|p| p.text.contains("rixver"))
    });
    assert_eq!(piece(&boxes, "rixver").weight, 700);

    // Down keeps the column, onto the next line; Up comes back to it.
    let first = text().find("boats").unwrap();
    jump(first);
    let line = boxes.get_caret_height();
    let top = boxes.get_caret_y();
    // Where the character under the caret is on the next line depends on
    // the fonts, so the box's own layout says where it should land.
    let below = boxes.invoke_hit(0, boxes.get_caret_x(), top + 1.5 * line) as usize;
    let seven = text().find("Seven").unwrap();
    assert!(below > seven && below < seven + 10, "{below}");
    press(window, Key::DownArrow);
    wait_for(&editor_window, "a line down", || {
        (boxes.get_caret_y() - (top + line)).abs() < 1.0
    });
    press(window, "Q");
    wait_for(&editor_window, "typed a line down", || text().contains('Q'));
    assert_eq!(text().find('Q').unwrap(), below, "{}", text());
    let above = boxes.invoke_hit(0, boxes.get_caret_x(), top + 0.5 * line) as usize;
    assert!(above >= first && above < first + 5, "{above}");
    press(window, Key::UpArrow);
    press(window, "Z");
    wait_for(&editor_window, "typed a line up", || text().contains('Z'));
    assert_eq!(text().find('Z').unwrap(), above, "{}", text());

    // The end of the line, then Backspace: the `TextInput`'s own keys
    // still work.
    line_end(window);
    press(window, "!");
    wait_for(&editor_window, "typed at the end", || {
        text().contains("bend!")
    });
    press(window, Key::Backspace);
    wait_for(&editor_window, "deleted", || !text().contains("bend!"));

    // Up from the first line goes to the start of the words.
    jump(text().find("Verse").unwrap() + 3);
    press(window, Key::UpArrow);
    press(window, "@");
    wait_for(&editor_window, "typed at the start", || {
        text().starts_with('@')
    });

    // A long song with formatting on every line: a letter typed lays out
    // only its own line again. (On an M-series Mac in a debug build a key
    // takes about 150 ms here, most of it the hidden `TextInput`'s own;
    // the box before this one took 500 ms. The limit allows for slower
    // test machines.)
    let mut long = String::from("Verse 1");
    for i in 0..200 {
        long.push_str("\nMade-up filler line ");
        long.push_str(&i.to_string());
        long.push_str(" with words");
    }
    editor.set_words_text(long.as_str().into());
    editor.invoke_sheet_edited(0, long.as_str().into());
    let bold = (0..200)
        .map(|i| long.find(&format!("line {i} ")).unwrap())
        .collect::<Vec<_>>();
    for at in bold.iter().rev() {
        editor.set_style_index(0);
        boxes.invoke_moved(0, *at as i32, (*at + 4) as i32);
        editor.invoke_sheet_cursor(0, *at as i32, (*at + 4) as i32);
        editor.invoke_format(0, "bold".into());
    }
    wait_for(&editor_window, "every line bold", || {
        pieces(&boxes).iter().filter(|p| p.weight == 700).count() >= 200
    });
    jump(long.find("line 100 ").unwrap() + 2);
    let started = Instant::now();
    press(window, "k");
    let took = started.elapsed();
    assert!(text().contains("likne 100"));
    eprintln!("a letter typed in a 200-line song with formatting: {took:?}");
    assert!(took < Duration::from_millis(1500), "{took:?}");

    // Page Down moves the cursor a page on, and the words scroll with it.
    jump(long.find("line 3 ").unwrap());
    let top = boxes.get_caret_y();
    press(window, Key::PageDown);
    wait_for(&editor_window, "a page down", || {
        boxes.get_caret_y() > top + 5.0 * boxes.get_caret_height()
    });
    press(window, Key::PageUp);
    wait_for(&editor_window, "a page up", || {
        (boxes.get_caret_y() - top).abs() < 1.0
    });
}
