//! Chords in the editor: showing or hiding them, the notation they are
//! written in, transposing, and the © button beside the copyright.
//!
//! Each button runs an `opal-api` command, as the palette, shortcuts and
//! MCP clients do. Showing chords and their notation are settings the core
//! keeps (`settings.set_chords`, `editor.toggle_chords`); transposing and
//! the © change the editor's unsaved copy, so the core passes them back as
//! `Event::EditorRequested` and the editor makes the change here.

use opal_api::{ChordNotation, ChordSettings, EditorRequest};
use opal_model::{Body, Notation, TransposeProblem};
use serde_json::Value;
use slint::{ComponentHandle, SharedString};

use super::Operator;
use super::editor::{Shown, key_name};
use crate::editing::lines::ChordView;
use crate::shortcuts::{KeyPress, display_notation};

/// The model's notation for the setting's.
pub(super) const fn notation(notation: ChordNotation) -> Notation {
    match notation {
        ChordNotation::English => Notation::English,
        ChordNotation::German => Notation::German,
        ChordNotation::NeoLatin => Notation::NeoLatin,
    }
}

/// How the editor's sheets show chords with these settings.
pub(super) const fn chord_view(chords: ChordSettings) -> ChordView {
    ChordView {
        hidden: chords.hidden_in_editor,
        notation: notation(chords.notation),
    }
}

/// The page the Arrangements tab is, in the editor's tab numbers.
const ARRANGEMENTS_TAB: i32 = 2;

impl Operator {
    /// The chord buttons' tooltips, with their keyboard shortcuts as
    /// Settings › Shortcuts has them now.
    pub(super) fn set_chord_texts(&self) {
        let model = self.editor_model();
        let t = |id: &str| SharedString::from(self.text.text(id));
        let with_keys = |id: &str, command: &str| -> SharedString {
            let action = self.text.text(id);
            let keys = self.keymap.borrow().keys_for(command).to_vec();
            match keys.first() {
                Some(key) => self
                    .text
                    .text_with(
                        "editor-with-keys",
                        &[
                            ("action", &action),
                            ("keys", &display_notation(&self.text, key)),
                        ],
                    )
                    .into(),
                None => action.into(),
            }
        };
        model.set_chords_show_text(with_keys("editor-chords-show", "editor.toggle_chords"));
        model.set_chords_hide_text(with_keys("editor-chords-hide", "editor.toggle_chords"));
        model.set_transpose_label(t("editor-transpose"));
        model.set_transpose_up_text(with_keys("editor-transpose-up", "editor.transpose_up"));
        model.set_transpose_down_text(with_keys("editor-transpose-down", "editor.transpose_down"));
        model.set_no_key_text(t("editor-transpose-no-key"));
        model.set_copyright_symbol_text(with_keys(
            "editor-copyright-symbol",
            "editor.insert_copyright",
        ));
    }

    pub(super) fn connect_chords(&self) {
        let model = self.editor_model();
        {
            let weak = self.this.clone();
            model.on_toggle_chords(move || {
                opal_crash::guard(|| {
                    if let Some(o) = weak.upgrade() {
                        o.dispatch(opal_api::ToggleEditorChords {}.into());
                    }
                });
            });
        }
        {
            let weak = self.this.clone();
            model.on_transpose(move |semitones, arrangement| {
                opal_crash::guard(|| {
                    if let Some(o) = weak.upgrade() {
                        o.dispatch_transpose(semitones, arrangement);
                    }
                });
            });
        }
        {
            let weak = self.this.clone();
            model.on_insert_copyright(move || {
                opal_crash::guard(|| {
                    if let Some(o) = weak.upgrade() {
                        o.dispatch(opal_api::InsertCopyright {}.into());
                    }
                });
            });
        }
        {
            let weak = self.this.clone();
            model.on_key_pressed(move |text, control, alt, shift, meta| {
                opal_crash::guard(|| {
                    let press = KeyPress {
                        text: text.to_string(),
                        control,
                        alt,
                        shift,
                        meta,
                    };
                    weak.upgrade().is_some_and(|o| o.editor_key_pressed(&press))
                })
            });
        }
    }

    /// Runs `editor.transpose_up` or `editor.transpose_down`: for the
    /// chosen arrangement's key when `arrangement`, otherwise the song.
    fn dispatch_transpose(&self, semitones: i32, arrangement: bool) {
        let arrangement = arrangement.then(|| self.chosen_arrangement()).flatten();
        let command = if semitones > 0 {
            opal_api::TransposeUp { arrangement }.into()
        } else {
            opal_api::TransposeDown { arrangement }.into()
        };
        self.dispatch(command);
    }

    /// The id of the arrangement chosen on the Arrangements page.
    fn chosen_arrangement(&self) -> Option<String> {
        let view = self.editor.borrow();
        let lyrics = view.draft.as_ref()?.item().body.lyrics()?;
        lyrics
            .variations
            .get(view.variation)
            .map(|variation| variation.id.as_str().to_owned())
    }

    /// A key the editor window's fields didn't use. Runs the editor
    /// command bound to it (Settings › Shortcuts), if there is one.
    fn editor_key_pressed(&self, press: &KeyPress) -> bool {
        if let Some(field) = find_shortcut(press) {
            self.open_find(field);
            return true;
        }
        let Some(keys) = press.notation() else {
            return false;
        };
        let found = self.keymap.borrow().lookup(&keys);
        let Some(descriptor) = found else {
            return false;
        };
        match descriptor.meta().id {
            // On the Arrangements page, the keys move the chosen
            // arrangement, as the buttons there do.
            id @ ("editor.transpose_up" | "editor.transpose_down") => {
                let on_arrangements = self.editor_model().get_tab() == ARRANGEMENTS_TAB;
                self.dispatch_transpose(
                    if id == "editor.transpose_up" { 1 } else { -1 },
                    on_arrangements,
                );
                true
            }
            id if id.starts_with("editor.") => {
                self.run(descriptor, Value::Null, false);
                true
            }
            _ => false,
        }
    }

    /// Opens Find & Replace on the Home tab with the keyboard in `field`
    /// ("find" or "replace"), or puts it there if it is open.
    fn open_find(&self, field: &str) {
        let flyouts = self.editor_window.global::<crate::RibbonFlyouts<'_>>();
        flyouts.set_find_field(field.into());
        if flyouts.get_open() == "find" {
            flyouts.set_find_focus(flyouts.get_find_focus() + 1);
            return;
        }
        self.editor_model().set_ribbon_tab("home".into());
        // Once the Home tab is laid out, its button opens it.
        let window = self.editor_window.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(30), move || {
            if let Some(window) = window.upgrade() {
                window
                    .global::<crate::RibbonFlyouts<'_>>()
                    .set_requested("find".into());
            }
        });
    }

    /// Follows a change to how chords are shown.
    pub(super) fn editor_chords(&self, chords: ChordSettings) {
        {
            let mut view = self.editor.borrow_mut();
            if view.chords == chords {
                return;
            }
            view.chords = chords;
            if let Some(draft) = &mut view.draft {
                draft.set_chord_view(chord_view(chords));
            }
        }
        self.show_editor(Shown::Details);
        self.show_editor(Shown::Words);
    }

    /// Does what the core passed on for the item `id` open in the editor.
    pub(super) fn editor_request(&self, id: &str, request: &EditorRequest) {
        if self.editor.borrow().id.as_deref() != Some(id) {
            return;
        }
        match request {
            EditorRequest::Transpose {
                semitones,
                arrangement,
            } => self.editor_transpose(*semitones, arrangement.as_deref()),
            EditorRequest::InsertCopyright => self.editor_insert_copyright(),
            EditorRequest::ChangeSlide { .. }
            | EditorRequest::ResetSlide { .. }
            | EditorRequest::ResetGroup { .. } => {
                self.slide_request(request);
            }
            EditorRequest::ResetThemeGroup { group, layer } => {
                self.theme_editor_reset_group(*group, layer.as_deref());
            }
            // Loops open in the editor with the loop editor, which makes
            // these changes (`opal_core::loops::edit_loop`).
            EditorRequest::LoopAddItems { .. }
            | EditorRequest::LoopRemoveItems { .. }
            | EditorRequest::LoopMoveItems { .. }
            | EditorRequest::LoopSetTiming { .. }
            | EditorRequest::LoopSetTransition { .. }
            | EditorRequest::LoopResetItems { .. }
            | EditorRequest::LoopSetRepeat { .. }
            | EditorRequest::LoopSetItem { .. } => self.loop_request(request),
        }
    }

    fn editor_transpose(&self, semitones: i32, arrangement: Option<&str>) {
        let mut result = None;
        let index = arrangement.map(|id| {
            let view = self.editor.borrow();
            view.draft
                .as_ref()
                .and_then(|d| d.item().body.lyrics())
                .and_then(|lyrics| lyrics.variations.iter().position(|v| v.id.as_str() == id))
        });
        if let Some(None) = index {
            let arrangement = arrangement.unwrap_or_default();
            self.show_message(
                &self
                    .text
                    .text_with("error-variation-not-found", &[("variation", arrangement)]),
                true,
            );
            return;
        }
        self.edit(Shown::Words, |draft| {
            result = Some(match index.flatten() {
                Some(index) => draft.transpose_variation(index, semitones),
                None => draft.transpose(semitones),
            });
        });
        match result {
            Some(Err(problem)) => {
                let message = match problem {
                    TransposeProblem::NoChords => "editor-transpose-nothing",
                    TransposeProblem::NoSongKey => "editor-transpose-needs-key",
                };
                self.show_message(&self.text.text(message), true);
            }
            Some(Ok(_)) => self.show_editor(Shown::Details),
            None => {}
        }
    }

    /// Puts © (and a space) at the start of the copyright, unless it is
    /// there already, and puts the cursor after it.
    fn editor_insert_copyright(&self) {
        const SYMBOL: &str = "© ";
        self.edit(Shown::Details, |draft| {
            draft.change_song(|core| {
                let now = core.copyright.as_deref().unwrap_or_default().trim_start();
                if !now.starts_with('©') {
                    core.copyright = Some(format!("{SYMBOL}{now}").trim_end().to_owned());
                }
            });
        });
        let model = self.editor_model();
        let copyright = model.get_copyright();
        let cursor = copyright
            .strip_prefix(SYMBOL)
            .map_or('©'.len_utf8(), |_| SYMBOL.len());
        model.set_copyright_cursor(i32::try_from(cursor).unwrap_or(0));
        model.set_copyright_focus(model.get_copyright_focus() + 1);
        // The © goes in on the Details page.
        if model.get_tab() != 0 {
            self.editor_model().set_tab(0);
        }
    }

    /// The chord buttons: whether chords show, whether the song can be
    /// transposed, and its key.
    pub(super) fn show_chord_controls(&self) {
        let model = self.editor_model();
        let view = self.editor.borrow();
        model.set_chords_shown(!view.chords.hidden_in_editor);
        let Some(draft) = &view.draft else { return };
        let key = match &draft.item().body {
            Body::Song { core, .. } => core.key.clone(),
            _ => None,
        };
        model.set_can_transpose(!draft.is_read_only() && (key.is_some() || draft.has_chords()));
        model.set_transpose_key(
            key.map_or_default(|key| key_name(&key, notation(view.chords.notation)))
                .into(),
        );
    }
}

/// Which field of Find & Replace a key opens it in, if it is one of its
/// shortcuts: Ctrl+F (Cmd+F) for Find; Ctrl+H, or Cmd+Option+F on macOS, for
/// Replace.
fn find_shortcut(press: &KeyPress) -> Option<&'static str> {
    if !press.control || press.meta {
        return None;
    }
    let key = press.text.to_lowercase();
    match key.as_str() {
        "f" if !press.alt && !press.shift => Some("find"),
        // Option turns F into ƒ on a Mac keyboard.
        "f" | "\u{192}" if cfg!(target_os = "macos") && press.alt && !press.shift => {
            Some("replace")
        }
        "h" if !cfg!(target_os = "macos") && !press.alt && !press.shift => Some("replace"),
        _ => None,
    }
}
