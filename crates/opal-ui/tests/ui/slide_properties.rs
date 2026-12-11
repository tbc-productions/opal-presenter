//! The slide's own properties in the song editor, against a real core and
//! library: a change for the slide at the cursor, one for its section, a
//! reset and a reset of the whole slide, each through `editor.change_slide`
//! and `editor.reset_slide`, saved with the song.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use opal_api::{AddSongFromText, CreateLibrary, Event, GetItem, OpenEditor};
use opal_core::{CoreBuilder, CoreHandle};
use opal_ui::operator::Operator;
use opal_ui::{EditorModel, SlideModel};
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
            "timed out: {what}"
        );
        pump(20);
    }
}

fn item(core: &CoreHandle, runtime: &tokio::runtime::Runtime, id: &str) -> Value {
    runtime
        .block_on(core.ask(GetItem { id: id.into() }))
        .unwrap()
        .item
}

fn has(list: &str, key: &str) -> bool {
    list.contains(&format!(",{key},"))
}

#[allow(
    clippy::too_many_lines,
    reason = "one walk through the properties, step by step"
)]
pub(super) fn slide_properties_change_the_slide_its_section_and_reset() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dir = TempDir::new("slide-properties");
    let cache = TempDir::new("slide-properties-cache");
    let core = CoreBuilder::new()
        .library_cache_dir(&cache.0)
        .spawn_on(runtime.handle());
    runtime
        .block_on(core.dispatch(CreateLibrary {
            path: dir.0.join("Library").to_string_lossy().into_owned(),
            name: "Church".into(),
        }))
        .unwrap();
    let words =
        "Verse 1\nAmber river morning\n\nQuiet harbour evening\n\nChorus\nSilver window open";
    let added = runtime
        .block_on(core.dispatch(AddSongFromText {
            text: words.into(),
            title: Some("Sample".into()),
        }))
        .unwrap();
    let id = added
        .events
        .iter()
        .find_map(|event| match event {
            Event::LibraryItemAdded { id, .. } => Some(id.clone()),
            _ => None,
        })
        .expect("a song was added");

    let operator =
        Operator::new(core.clone(), opal_docking::panels::default_layout(), None).unwrap();
    operator.show().unwrap();
    runtime
        .block_on(core.dispatch(OpenEditor {
            id: id.clone(),
            entry: None,
        }))
        .unwrap();
    wait_for("the editor window", || operator.editor_window().is_some());
    let editor_window = operator.editor_window().unwrap().clone_strong();
    let editor = editor_window.global::<EditorModel<'_>>();
    let slide = editor_window.global::<SlideModel<'_>>();
    wait_for("the editor", || editor.get_open() && editor.get_tab() == 1);

    // The cursor in the verse's second slide.
    let text = editor.get_words_text().to_string();
    let at = i32::try_from(text.find("Quiet").unwrap()).unwrap();
    editor.invoke_sheet_cursor(0, at, at);
    wait_for("the slide's properties", || slide.get_available());
    assert_eq!(slide.get_scope(), 0, "a change is for this slide at first");
    assert_eq!(slide.get_scopes().row_count(), 3);

    // Its opacity, for this slide only.
    slide.invoke_box_changed("opacity".into(), 50.0, true);
    wait_for("the opacity change", || {
        has(&slide.get_marks().here, "opacity") && (slide.get_box().opacity - 50.0).abs() < 0.5
    });
    assert!(slide.get_can_reset());
    assert!(editor.get_can_save());

    // The size, for the whole verse: seen from the slide as the verse's.
    slide.set_scope(1);
    slide.invoke_scope_chosen(1);
    slide.invoke_text_number("size".into(), 40.0, true);
    wait_for("the size change", || has(&slide.get_marks().here, "size"));
    slide.set_scope(0);
    slide.invoke_scope_chosen(0);
    wait_for("the slide's marks", || {
        let marks = slide.get_marks();
        has(&marks.section, "size") && !has(&marks.here, "size") && has(&marks.here, "opacity")
    });

    // A slider being dragged changes nothing until it is let go.
    slide.invoke_box_changed("rotation".into(), 12.0, false);
    pump(100);
    assert!(!has(&slide.get_marks().here, "rotation"));

    // The footer off, then reset; then everything on this slide reset.
    slide.invoke_footer_toggled(false);
    wait_for("the footer", || !slide.get_footer());
    slide.invoke_reset("footer".into());
    wait_for("the footer back", || slide.get_footer());
    slide.invoke_box_changed("rotation".into(), 12.0, true);
    wait_for("the rotation", || has(&slide.get_marks().here, "rotation"));
    slide.invoke_reset_scope();
    wait_for("the slide reset", || slide.get_marks().here == ",");
    assert!(
        has(&slide.get_marks().section, "size"),
        "the verse keeps its own"
    );

    // Restoring Typography on this slide takes away its own size and
    // colour, and only those: its opacity stays, and so does the verse's
    // size. Its restore button shows while the group has changes here.
    assert!(!has(&slide.get_changed_groups(), "typography"));
    slide.invoke_text_number("size".into(), 30.0, true);
    wait_for("the slide's size", || has(&slide.get_marks().here, "size"));
    slide.invoke_text_colour("colour".into(), "#FFD36E".into(), 1.0);
    wait_for("the slide's colour", || {
        has(&slide.get_marks().here, "colour")
    });
    slide.invoke_box_changed("opacity".into(), 60.0, true);
    wait_for("the slide's opacity", || {
        has(&slide.get_marks().here, "opacity")
    });
    assert!(has(&slide.get_changed_groups(), "typography"));
    assert!(has(&slide.get_changed_groups(), "text-box"));
    slide.invoke_reset_group("typography".into());
    wait_for("Typography restored", || {
        let here = slide.get_marks().here;
        !has(&here, "size") && !has(&here, "colour")
    });
    assert!(has(&slide.get_marks().here, "opacity"));
    assert!(has(&slide.get_marks().section, "size"), "the verse's stays");
    assert!(!has(&slide.get_changed_groups(), "typography"));
    assert!(has(&slide.get_changed_groups(), "text-box"));

    // Undo brings both back in one step; Redo takes them away again.
    assert!(operator.editor_undo(false));
    wait_for("Typography back", || {
        let here = slide.get_marks().here;
        has(&here, "size") && has(&here, "colour") && has(&here, "opacity")
    });
    assert!(has(&slide.get_changed_groups(), "typography"));
    assert!(operator.editor_undo(true));
    wait_for("Typography restored again", || {
        !has(&slide.get_marks().here, "size")
    });
    slide.invoke_reset_group("text-box".into());
    wait_for("the text box restored", || slide.get_marks().here == ",");

    // Saved with the song: only the verse's size is left.
    assert!(
        editor.get_can_save(),
        "{} {}",
        editor.get_status(),
        editor.get_issues_text()
    );
    editor.invoke_save();
    wait_for("saving", || {
        operator.editor_window().is_none() || !editor.get_has_changes()
    });
    let saved = item(&core, &runtime, &id);
    let overrides = &saved["theme"]["overrides"];
    let sections = overrides["sections"].as_object().unwrap();
    assert_eq!(sections.len(), 1, "{overrides}");
    let verse = sections.values().next().unwrap();
    assert!(verse.get("slides").is_none(), "{overrides}");
    let layers = verse["layers"].as_object().unwrap();
    let size = layers.values().next().unwrap()["format"]["size"]
        .as_f64()
        .unwrap();
    assert!((size - 40.0 / 0.75 / 1080.0).abs() < 1e-3, "{size}");
}
