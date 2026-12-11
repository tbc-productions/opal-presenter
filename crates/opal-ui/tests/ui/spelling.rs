//! Spell checking in the editor's fields, against a pretend checker: what
//! the menu's items do (a suggestion, Ignore spelling, Add to dictionary),
//! through the callbacks they call, and a word left half-typed being
//! checked once the cursor leaves it or the field loses the keyboard.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use opal_api::{CreateLibrary, Event, OpenEditor, SaveItem};
use opal_core::CoreBuilder;
use opal_spell::{Backend, Checker, Fake};
use opal_ui::operator::Operator;
use opal_ui::{EditorModel, Spelling};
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

std::thread_local! {
    // The editor window, whose fields are only made once something looks
    // through them (the testing backend draws nothing).
    static EDITOR: std::cell::RefCell<Option<opal_ui::EditorWindow>> = const { std::cell::RefCell::new(None) };
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    loop {
        EDITOR.with_borrow(|editor| {
            if let Some(editor) = editor {
                let _ =
                    i_slint_backend_testing::ElementHandle::find_by_accessible_label(editor, "")
                        .count();
            }
        });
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

/// Every word field `field` marks, in order.
fn marks(spelling: &Spelling<'_>, field: usize) -> Vec<String> {
    let Some(state) = spelling.get_fields().row_data(field) else {
        return Vec::new();
    };
    state
        .lines
        .iter()
        .flat_map(|line| {
            line.words
                .iter()
                .map(|w| w.word.to_string())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Field `field`'s text, as the spelling sees it.
fn text_of(spelling: &Spelling<'_>, field: usize) -> String {
    spelling
        .get_fields()
        .row_data(field)
        .map_or_else(String::new, |state| {
            state
                .lines
                .iter()
                .map(|line| line.text.to_string())
                .collect::<Vec<_>>()
                .join("\n")
        })
}

/// Where `word` is marked in field `field`: its line and its place there.
fn place(spelling: &Spelling<'_>, field: usize, word: &str) -> (i32, i32) {
    let state = spelling.get_fields().row_data(field).unwrap();
    for (l, line) in state.lines.iter().enumerate() {
        if let Some(w) = line.words.iter().position(|w| w.word == word) {
            return (i32::try_from(l).unwrap(), i32::try_from(w).unwrap());
        }
    }
    panic!("{word} isn't marked in field {field}");
}

fn press(window: &slint::Window, text: impl Into<SharedString>) {
    let text = text.into();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
}

/// The field's own Undo (or Redo) keys.
fn undo(window: &slint::Window, redo: bool) {
    let control: SharedString = Key::Control.into();
    let shift: SharedString = Key::Shift.into();
    window.dispatch_event(WindowEvent::KeyPressed {
        text: control.clone(),
    });
    if redo {
        window.dispatch_event(WindowEvent::KeyPressed {
            text: shift.clone(),
        });
    }
    press(window, "z");
    if redo {
        window.dispatch_event(WindowEvent::KeyReleased { text: shift });
    }
    window.dispatch_event(WindowEvent::KeyReleased { text: control });
}

fn song() -> serde_json::Value {
    serde_json::json!({
        "format": "opal-item",
        "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-5a1e5a1e0001",
        "kind": "song",
        "title": "Lantern Song",
        "created": "2026-12-02T09:00:00+11:00",
        "modified": "2026-12-02T09:00:00+11:00",
        "core": {"copyright": "Made by a lanturn maker by the medow in the kitchn"},
        "metadata": {},
        "content": {
            "language": "en",
            "sections": [{"id": "v1", "type": "verse", "label": "Verse 1", "slides": [[
                "A lanturn glows in the medow",
                "The gl[G]owwing hills"
            ]]}]
        }
    })
}

#[allow(
    clippy::too_many_lines,
    reason = "one walk through the menu's choices, field by field"
)]
pub(super) fn the_spelling_menu_and_half_typed_words() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("spelling");
    let cache = TempDir::new("spelling-cache");
    let checker = Checker::with(|| {
        Some(Box::new(Fake::parse(
            "lanturn:lantern,medow:meadow,glowwing:glowing,kitchn:kitchen,blorp:blurb,flimp:flimsy",
        )) as Box<dyn Backend>)
    });
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .spell_port(Arc::new(opal_ui::spelling::SpellPort(checker.clone())))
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
    operator.set_spell_checker(checker);
    operator.show().unwrap();
    runtime
        .block_on(core.dispatch(OpenEditor { id, entry: None }))
        .unwrap();
    wait_for("the editor window", || operator.editor_window().is_some());
    let editor_window = operator.editor_window().unwrap().clone_strong();
    EDITOR.set(Some(editor_window.clone_strong()));
    let editor = editor_window.global::<EditorModel<'_>>();
    let spelling = editor_window.global::<Spelling<'_>>();
    wait_for("the editor", || editor.get_open());

    // The words box marks the misspelt words: the heading isn't checked,
    // and the chord inside "gl[G]owwing" leaves it one word.
    wait_for("the words' marks", || {
        marks(&spelling, 0) == ["lanturn", "medow", "glowwing"]
    });
    // The Details page's copyright marks its own.
    editor.set_tab(0);
    wait_for("the copyright's marks", || {
        marks(&spelling, 2) == ["lanturn", "medow", "kitchn"]
    });

    // Ignore spelling and Add to dictionary: the word is no longer marked
    // in any field.
    spelling.invoke_ignore("medow".into());
    wait_for("medow ignored everywhere", || {
        marks(&spelling, 0) == ["lanturn", "glowwing"]
            && marks(&spelling, 2) == ["lanturn", "kitchn"]
    });
    spelling.invoke_learn("lanturn".into());
    wait_for("lanturn learnt everywhere", || {
        marks(&spelling, 0) == ["glowwing"] && marks(&spelling, 2) == ["kitchn"]
    });

    // The rest types into the fields, which Windows CI can't do;
    // there it is checked by hand.
    if cfg!(windows) {
        return;
    }
    let window = editor_window.window();
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));

    // A suggestion for a word with a chord inside: the chord stays before
    // the same letter, the mark goes, and Undo and Redo each take one step.
    editor.set_tab(1);
    wait_for("the words box", || !marks(&spelling, 0).is_empty());
    let (line, word) = place(&spelling, 0, "glowwing");
    spelling.invoke_choose(0, line, word, "glowing".into());
    wait_for("the suggestion in place", || {
        editor.get_words_text().contains("The gl[G]owing hills")
    });
    wait_for("its mark gone", || marks(&spelling, 0).is_empty());
    assert!(
        editor
            .get_words_text()
            .contains("A lanturn glows in the medow")
    );
    // The cursor is after the word put in: typing goes there (and Undo
    // takes the letter out again).
    press(window, "s");
    wait_for("typed after it", || {
        editor.get_words_text().contains("The gl[G]owings hills")
    });
    undo(window, false);
    wait_for("the letter undone", || {
        editor.get_words_text().contains("The gl[G]owing hills")
    });
    // One Undo brings the misspelt word back, with its mark; one Redo
    // puts the suggestion back.
    undo(window, false);
    wait_for("undone", || {
        editor.get_words_text().contains("The gl[G]owwing hills")
            && marks(&spelling, 0) == ["glowwing"]
    });
    undo(window, true);
    wait_for("redone", || {
        editor.get_words_text().contains("The gl[G]owing hills") && marks(&spelling, 0).is_empty()
    });

    // A suggestion in a SpellText field (copyright): the same.
    editor.set_tab(0);
    wait_for("the copyright field", || marks(&spelling, 2) == ["kitchn"]);
    let (line, word) = place(&spelling, 2, "kitchn");
    spelling.invoke_choose(2, line, word, "kitchen".into());
    let copyright = "Made by a lanturn maker by the medow in the kitchen";
    wait_for("the copyright's suggestion", || {
        text_of(&spelling, 2) == copyright && marks(&spelling, 2).is_empty()
    });
    undo(window, false);
    wait_for("the copyright undone", || {
        text_of(&spelling, 2).ends_with("in the kitchn") && marks(&spelling, 2) == ["kitchn"]
    });
    undo(window, true);
    wait_for("the copyright redone", || {
        text_of(&spelling, 2) == copyright && marks(&spelling, 2).is_empty()
    });

    // A word typed at the end isn't marked while it is being typed…
    // To the end of the text (arrows stop there).
    for _ in 0..12 {
        press(window, Key::RightArrow);
    }
    for key in [" ", "b", "l", "o", "r", "p"] {
        press(window, key);
    }
    wait_for("blorp typed", || {
        text_of(&spelling, 2).ends_with("kitchen blorp")
    });
    pump(100);
    assert_eq!(marks(&spelling, 2), Vec::<String>::new());
    // …but is once the cursor leaves it.
    for _ in 0..6 {
        press(window, Key::LeftArrow);
    }
    wait_for("blorp marked once left", || {
        marks(&spelling, 2) == ["blorp"]
    });

    // Or once the field loses the keyboard.
    for _ in 0..6 {
        press(window, Key::RightArrow);
    }
    for key in [" ", "f", "l", "i", "m", "p"] {
        press(window, key);
    }
    wait_for("flimp typed", || {
        text_of(&spelling, 2).ends_with("blorp flimp")
    });
    pump(100);
    assert_eq!(marks(&spelling, 2), ["blorp"]);
    press(window, Key::Tab);
    wait_for("flimp marked once the field is left", || {
        marks(&spelling, 2) == ["blorp", "flimp"]
    });
    assert!(!text_of(&spelling, 2).contains('\t'));
}
