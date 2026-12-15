//! Spell checking in the text fields: each field's lines and their
//! misspelt words (`Spelling.fields`, `ui/spelling.slint`), kept in step
//! with what is typed and checked off the interface's thread.
//!
//! As a field's text changes, its lines are updated at once, keeping the
//! misspelt words of lines that didn't change, so underlines never trail
//! the text; then the field is checked again. The checker answers on its
//! own thread; an answer for text that has since changed is dropped.

use std::rc::Rc;
use std::time::Duration;

use opal_api::{IgnoreSpelling, LearnSpelling, SpellingSettings};
use opal_spell::{Checker, Misspelling, Piece};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::{Operator, spawn};
use crate::spelling::chords_in;
use crate::{SpellField, SpellLine, SpellPlace, SpellWord, Spelling};

/// How many fields are checked; the `.slint` files number them: 0 the
/// song and slides editor's words, 1 an arrangement's words, 2 copyright,
/// 3 an item's notes, 4 a service entry's notes, 5 an alert's message, 6
/// Import song's words, and 7 to 10 Settings' templates (a new service's
/// name, the song footer, the Bible reference and the Bible footer).
const FIELDS: usize = 11;

/// The fields that are templates, whose field pills aren't checked.
const fn is_template(field: usize) -> bool {
    field >= 7 && field <= 10
}

/// Import song's words.
pub(super) const IMPORT_FIELD: usize = 6;

/// The fields that are sheets of song words, with headings and chords.
const fn is_sheet(field: usize) -> bool {
    field <= 1 || field == IMPORT_FIELD
}

/// The sheet (as `Sheet.where` numbers them) that sheet field `field` is.
fn sheet_place(field: usize) -> i32 {
    if field == IMPORT_FIELD {
        super::words_box::IMPORT_SHEET
    } else {
        to_int(field)
    }
}

/// What the checker found in one field's text.
struct Found {
    field: usize,
    generation: u64,
    lines: Vec<String>,
    words: Vec<Vec<Misspelling>>,
}

struct FieldState {
    text: String,
    lines: Rc<VecModel<SpellLine>>,
    /// Counts the field's checks, so a late answer is dropped.
    generation: u64,
    /// Where a word was being typed when the field was last checked: it
    /// wasn't marked, so it is checked again once the cursor leaves it or
    /// the field loses the keyboard.
    typing: Option<usize>,
}

/// The fields' lines and misspelt words, and the checker.
pub(super) struct SpellView {
    checker: Checker,
    settings: SpellingSettings,
    available: bool,
    fields: Vec<FieldState>,
    model: Rc<VecModel<SpellField>>,
    answers: Option<tokio::sync::mpsc::UnboundedSender<Found>>,
    /// Counts the spellings chosen from menus (`Spelling.replacing`).
    replaced: i32,
    /// Where the cursor goes once a chosen spelling is in.
    placing: Option<crate::SpellReplace>,
    /// Waits for the cursor to settle after a key, before checking a word
    /// it left.
    settle: Rc<slint::Timer>,
}

impl Default for SpellView {
    fn default() -> Self {
        let fields: Vec<FieldState> = (0..FIELDS)
            .map(|_| FieldState {
                text: String::new(),
                lines: Rc::new(VecModel::default()),
                generation: 0,
                typing: None,
            })
            .collect();
        let model = Rc::new(VecModel::from(
            fields
                .iter()
                .map(|field| SpellField {
                    lines: ModelRc::from(field.lines.clone()),
                })
                .collect::<Vec<_>>(),
        ));
        Self {
            checker: Checker::none(),
            settings: SpellingSettings::default(),
            available: false,
            fields,
            model,
            answers: None,
            replaced: 0,
            placing: None,
            settle: Rc::default(),
        }
    }
}

impl SpellView {
    const fn on(&self) -> bool {
        self.settings.on && self.available
    }
}

/// Where typing happened: the end of what was typed, when one letter was
/// typed (that word is still being typed). `None` for anything else: text
/// put in whole (opened, pasted, a suggestion) is checked whole.
fn typing_point(old: &str, new: &str) -> Option<usize> {
    let mut prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !new.is_char_boundary(prefix) || !old.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let most = old.len().min(new.len()) - prefix;
    let mut suffix = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(most)
        .take_while(|(a, b)| a == b)
        .count();
    while !new.is_char_boundary(new.len() - suffix) {
        suffix -= 1;
    }
    let end = new.len() - suffix;
    let typed = &new[prefix..end];
    let mut letters = typed.chars();
    let one_letter = letters.next().is_some_and(char::is_alphanumeric) && letters.next().is_none();
    (one_letter && old.len() + typed.len() == new.len()).then_some(end)
}

/// What replaces a misspelt word: `suggestion`, with any chord or other
/// hidden text that was inside the word (`hidden`, in bytes of `word`) put
/// back before the same letter it was before, counting letters from the
/// start; a chord past the end of the suggestion goes at its end.
fn with_chords(word: &str, hidden: &[std::ops::Range<usize>], suggestion: &str) -> String {
    let mut chords: Vec<(usize, &str)> = Vec::new();
    let mut letters = 0;
    let mut at = 0;
    while at < word.len() {
        if let Some(range) = hidden.iter().find(|range| range.start == at) {
            chords.push((letters, &word[range.clone()]));
            at = range.end;
            continue;
        }
        let c = word[at..].chars().next().unwrap_or_default();
        letters += 1;
        at += c.len_utf8().max(1);
    }
    let count = suggestion.chars().count();
    let mut out = String::new();
    for (i, c) in suggestion.chars().enumerate() {
        for (before, chord) in &chords {
            if *before == i {
                out.push_str(chord);
            }
        }
        out.push(c);
    }
    for (before, chord) in &chords {
        if *before >= count {
            out.push_str(chord);
        }
    }
    out
}

/// Where the word that ends at byte `end` of `text` starts.
fn word_start(text: &str, end: usize) -> usize {
    text[..end]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| c.is_alphanumeric() || opal_spell::words::is_apostrophe(c))
        .last()
        .map_or(end, |(at, _)| at)
}

/// Each line of `text` with where it starts.
fn lines_of(text: &str) -> Vec<(usize, &str)> {
    let mut start = 0;
    text.split('\n')
        .map(|line| {
            let at = start;
            start += line.len() + 1;
            (at, line)
        })
        .collect()
}

fn to_int(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// Updates `model` to `text`'s lines, keeping the misspelt words of the
/// lines before and after the change.
fn sync_lines(model: &VecModel<SpellLine>, text: &str) {
    let old: Vec<SpellLine> = model.iter().collect();
    let new = lines_of(text);
    let same = |a: &SpellLine, b: &str| a.text.as_str() == b;
    let before = old
        .iter()
        .zip(&new)
        .take_while(|(a, (_, b))| same(a, b))
        .count();
    let most = old.len().min(new.len()) - before;
    let after = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(most)
        .take_while(|(a, (_, b))| same(a, b))
        .count();
    let rows: Vec<SpellLine> = new
        .iter()
        .enumerate()
        .map(|(i, &(start, line))| {
            let kept = if i < before {
                Some(&old[i])
            } else if i >= new.len() - after {
                Some(&old[old.len() - (new.len() - i)])
            } else {
                None
            };
            SpellLine {
                start: to_int(start),
                text: line.into(),
                words: kept.map_or_else(ModelRc::default, |row| row.words.clone()),
            }
        })
        .collect();
    if rows.len() == old.len() {
        for (i, row) in rows.into_iter().enumerate() {
            let was = &old[i];
            if was.start != row.start || was.text != row.text {
                model.set_row_data(i, row);
            }
        }
    } else {
        model.set_vec(rows);
    }
}

fn same_words(model: &ModelRc<SpellWord>, found: &[SpellWord]) -> bool {
    model.row_count() == found.len()
        && model.iter().zip(found).all(|(a, b)| {
            a.start == b.start
                && a.end == b.end
                && a.word == b.word
                && a.suggestions.iter().eq(b.suggestions.iter())
        })
}

fn spell_word(found: &Misspelling) -> SpellWord {
    let suggestions: Vec<SharedString> = found
        .suggestions
        .iter()
        .map(|s| SharedString::from(s.as_str()))
        .collect();
    SpellWord {
        start: to_int(found.range.start),
        end: to_int(found.range.end),
        word: found.word.as_str().into(),
        suggestions: ModelRc::new(VecModel::from(suggestions)),
    }
}

/// Types `text` into whatever has the keyboard in `window`, once the menu
/// that chose it has closed, so it replaces the selection like typing and
/// Undo takes it out in one step.
/// Nothing typed deletes the selection instead, with Backspace. Then the
/// cursor goes where the chosen word ends.
fn type_later(
    window: slint::Weak<impl ComponentHandle + 'static>,
    operator: std::rc::Weak<Operator>,
    text: SharedString,
) {
    slint::Timer::single_shot(Duration::ZERO, move || {
        opal_crash::guard(|| {
            use slint::platform::{Key, WindowEvent};
            if let Some(window) = window.upgrade() {
                let window = window.window();
                let text = if text.is_empty() {
                    Key::Backspace.into()
                } else {
                    text
                };
                window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                window.dispatch_event(WindowEvent::KeyReleased { text });
            }
            if let Some(operator) = operator.upgrade() {
                operator.spell_place_cursor();
            }
        });
    });
}

/// The bytes `old` and `new` start and end with alike, so only what
/// differs is replaced: a suggestion that only adds or only removes letters
/// is then one edit, which one Undo takes back.
fn alike_ends(old: &str, new: &str) -> (usize, usize) {
    let prefix: usize = old
        .chars()
        .zip(new.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    let suffix: usize = old[prefix..]
        .chars()
        .rev()
        .zip(new[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum();
    (prefix, suffix)
}

impl Operator {
    /// Uses `checker` for the text fields: the one the core's spell port
    /// shares, so words ignored or learnt anywhere stop being marked.
    pub fn set_spell_checker(&self, checker: Checker) {
        self.spelling.borrow_mut().checker = checker;
        let operator = self.rc();
        spawn(async move {
            let available = operator
                .core
                .ask(opal_api::ListSpellingLanguages {})
                .await
                .is_ok_and(|languages| languages.available);
            operator.spelling.borrow_mut().available = available;
            if let Ok(settings) = operator.core.ask(opal_api::GetSettings {}).await {
                operator.show_spelling(settings.spelling);
            }
        });
    }

    /// Spell checks a new Import song window's words.
    pub(super) fn connect_import_spelling(&self, window: &crate::ImportSongWindow) {
        let global = window.global::<Spelling<'_>>();
        self.connect_spelling_in(&global, window.as_weak());
        global.set_on(self.spelling.borrow().on());
    }

    /// Runs `f` with each window's `Spelling`.
    fn each_spelling(&self, f: impl Fn(&Spelling<'_>)) {
        f(&self.window.global::<Spelling<'_>>());
        f(&self.editor_window.global::<Spelling<'_>>());
        if let Some(window) = self.import_song_window() {
            f(&window.global::<Spelling<'_>>());
        }
    }

    pub(super) fn connect_spelling(&self) {
        let (sender, mut answers) = tokio::sync::mpsc::unbounded_channel::<Found>();
        self.spelling.borrow_mut().answers = Some(sender);
        let weak = self.this.clone();
        spawn(async move {
            while let Some(found) = answers.recv().await {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                operator.spell_found(&found);
            }
        });
        self.connect_spelling_in(&self.window.global::<Spelling<'_>>(), self.window.as_weak());
        self.connect_spelling_in(
            &self.editor_window.global::<Spelling<'_>>(),
            self.editor_window.as_weak(),
        );
    }

    fn connect_spelling_in<W: ComponentHandle + 'static>(
        &self,
        global: &Spelling<'_>,
        window: slint::Weak<W>,
    ) {
        let text = &self.text;
        global.set_dotted(cfg!(target_os = "macos"));
        global.set_fields(ModelRc::from(self.spelling.borrow().model.clone()));
        global.set_ignore_text(text.text("spelling-ignore").into());
        global.set_learn_text(text.text("spelling-learn").into());
        global.set_no_guesses_text(text.text("spelling-no-guesses").into());
        global.set_undo_text(text.text("spelling-undo").into());
        global.set_redo_text(text.text("spelling-redo").into());
        global.set_cut_text(text.text("spelling-cut").into());
        global.set_copy_text(text.text("spelling-copy").into());
        global.set_paste_text(text.text("spelling-paste").into());
        global.set_select_all_text(text.text("spelling-select-all").into());
        let weak = self.this.clone();
        global.on_edited(move |field, text| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.spell_edited(field, &text);
                }
            });
        });
        let weak = self.this.clone();
        global.on_ignore(move |word| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.dispatch(
                        IgnoreSpelling {
                            word: word.to_string(),
                        }
                        .into(),
                    );
                }
            });
        });
        let weak = self.this.clone();
        global.on_learn(move |word| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.dispatch(
                        LearnSpelling {
                            word: word.to_string(),
                        }
                        .into(),
                    );
                }
            });
        });
        let weak = self.this.clone();
        global.on_type_text(move |text| {
            opal_crash::guard(|| type_later(window.clone(), weak.clone(), text));
        });
        let weak = self.this.clone();
        global.on_choose(move |field, line, word, suggestion| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.spell_choose(field, line, word, &suggestion);
                }
            });
        });
        let weak = self.this.clone();
        global.on_cursor_moved(move |field, offset| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.spell_cursor_moved(field, offset);
                }
            });
        });
        let weak = self.this.clone();
        global.on_left(move |field| {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.spell_left(field);
                }
            });
        });
        let weak = self.this.clone();
        global.on_word_at(move |field, offset| {
            opal_crash::guard(|| {
                weak.upgrade()
                    .map_or(SpellPlace { line: -1, word: -1 }, |operator| {
                        operator.spell_word_at(field, offset)
                    })
            })
        });
    }

    /// Shows spell checking as `settings` say, and checks every field again.
    pub(super) fn show_spelling(&self, settings: SpellingSettings) {
        let on = {
            let mut view = self.spelling.borrow_mut();
            view.checker.set_language(settings.language.clone());
            view.settings = settings;
            view.on()
        };
        self.each_spelling(|global| global.set_on(on));
        self.spell_check_all();
        self.words_lay_out(0);
        self.words_lay_out(1);
        self.words_lay_out(super::words_box::IMPORT_SHEET);
    }

    /// Offers the spell checker's languages in the settings dialog, after
    /// the computer's own; or says there is no checker.
    pub(super) fn show_spelling_languages(&self, languages: &opal_api::SpellingLanguages) {
        let model = self.window.global::<crate::SettingsModel<'_>>();
        let mut names = vec![SharedString::from(
            self.text.text("settings-spelling-system"),
        )];
        names.extend(
            languages
                .languages
                .iter()
                .map(|l| SharedString::from(l.name.as_str())),
        );
        model.set_spelling_languages(ModelRc::new(VecModel::from(names)));
        model.set_spelling_available(languages.available);
        model.set_spelling_hint(
            if languages.available {
                String::new()
            } else {
                self.text.text("settings-spelling-unavailable-hint")
            }
            .into(),
        );
    }

    /// Checks every field again: the language or the dictionary changed.
    pub(super) fn spell_check_all(&self) {
        for field in 0..FIELDS {
            self.spell_check(field, None);
        }
    }

    /// A suggestion chosen from a field's menu: the field replaces the word
    /// with it as if typed, keeping a chord that was inside the word.
    fn spell_choose(&self, field: i32, line: i32, word: i32, suggestion: &str) {
        let Some(index) = usize::try_from(field).ok().filter(|&f| f < FIELDS) else {
            return;
        };
        let replacing = {
            let mut view = self.spelling.borrow_mut();
            let state = &view.fields[index];
            let Some(row) = usize::try_from(line)
                .ok()
                .and_then(|l| state.lines.row_data(l))
            else {
                return;
            };
            let Some(found) = usize::try_from(word)
                .ok()
                .and_then(|w| row.words.row_data(w))
            else {
                return;
            };
            let (Ok(start), Ok(end)) = (usize::try_from(found.start), usize::try_from(found.end))
            else {
                return;
            };
            let Some(written) = row.text.get(start..end) else {
                return;
            };
            let hidden: Vec<std::ops::Range<usize>> = if is_sheet(index) {
                chords_in(&row.text)
                    .into_iter()
                    .filter(|r| r.start >= start && r.end <= end)
                    .map(|r| r.start - start..r.end - start)
                    .collect()
            } else {
                Vec::new()
            };
            let new = with_chords(written, &hidden, suggestion);
            if new == written {
                return;
            }
            let (prefix, suffix) = alike_ends(written, &new);
            let suffix = suffix.min(written.len() - prefix).min(new.len() - prefix);
            view.replaced += 1;
            let word_start = row.start + found.start;
            view.placing = Some(crate::SpellReplace {
                field,
                start: word_start + to_int(new.len()),
                end: word_start + to_int(new.len()),
                text: SharedString::new(),
                serial: view.replaced,
            });
            crate::SpellReplace {
                field,
                start: word_start + to_int(prefix),
                end: row.start + found.end - to_int(suffix),
                text: new[prefix..new.len() - suffix].into(),
                serial: view.replaced,
            }
        };
        self.each_spelling(|global| global.set_replacing(replacing.clone()));
    }

    /// After a chosen spelling is typed: the cursor goes to the end of the
    /// word.
    fn spell_place_cursor(&self) {
        let Some(placing) = self.spelling.borrow_mut().placing.take() else {
            return;
        };
        self.each_spelling(|global| global.set_placing(placing.clone()));
    }

    /// The cursor moved in field `field`: once it has settled (after the
    /// key's own change to the text), a word left half-typed is checked.
    fn spell_cursor_moved(&self, field: i32, offset: i32) {
        let Some(field) = usize::try_from(field).ok().filter(|&f| f < FIELDS) else {
            return;
        };
        let Ok(offset) = usize::try_from(offset) else {
            return;
        };
        let settle = self.spelling.borrow().settle.clone();
        let weak = self.this.clone();
        settle.start(slint::TimerMode::SingleShot, Duration::ZERO, move || {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                let left = {
                    let view = operator.spelling.borrow();
                    let state = &view.fields[field];
                    state.typing.is_some_and(|end| {
                        end > state.text.len()
                            || offset > end
                            || offset < word_start(&state.text, end)
                    })
                };
                if left {
                    operator.spell_check(field, None);
                }
            });
        });
    }

    /// Field `field` lost the keyboard: a word left half-typed is checked.
    fn spell_left(&self, field: i32) {
        let Some(field) = usize::try_from(field).ok().filter(|&f| f < FIELDS) else {
            return;
        };
        if self.spelling.borrow().fields[field].typing.is_some() {
            self.spell_check(field, None);
        }
    }

    fn spell_edited(&self, field: i32, text: &str) {
        let Some(field) = usize::try_from(field).ok().filter(|&f| f < FIELDS) else {
            return;
        };
        let (typing, lines) = {
            let mut view = self.spelling.borrow_mut();
            let state = &mut view.fields[field];
            if state.text == text {
                return;
            }
            let typing = typing_point(&state.text, text);
            text.clone_into(&mut state.text);
            (typing, state.lines.clone())
        };
        sync_lines(&lines, text);
        if is_sheet(field) {
            self.words_lay_out(sheet_place(field));
        }
        self.spell_check(field, typing);
    }

    /// Asks the checker about field `field`'s text, as it is now; a word
    /// ending at `typing` is still being typed.
    fn spell_check(&self, field: usize, typing: Option<usize>) {
        let (text, generation, checker, answers) = {
            let mut view = self.spelling.borrow_mut();
            if !view.on() || view.fields[field].text.is_empty() {
                return;
            }
            let checker = view.checker.clone();
            let answers = view.answers.clone();
            let state = &mut view.fields[field];
            state.generation += 1;
            state.typing = typing;
            (state.text.clone(), state.generation, checker, answers)
        };
        let Some(answers) = answers else { return };
        let headings = if is_sheet(field) {
            self.sheet_headings(sheet_place(field), &text)
        } else {
            Vec::new()
        };
        let lines = lines_of(&text);
        let pieces: Vec<Piece> = lines
            .iter()
            .enumerate()
            .map(|(i, &(start, line))| {
                if headings.get(i).copied().unwrap_or(false) {
                    return Piece::default();
                }
                Piece {
                    text: line.to_owned(),
                    hidden: if is_sheet(field) {
                        chords_in(line)
                    } else if is_template(field) {
                        opal_fluent::fields::runs(line)
                            .into_iter()
                            .map(|run| run.start..run.end)
                            .collect()
                    } else {
                        Vec::new()
                    },
                    typing_at: typing
                        .filter(|&at| at >= start && at <= start + line.len())
                        .map(|at| at - start),
                }
            })
            .collect();
        let lines: Vec<String> = lines.iter().map(|(_, line)| (*line).to_owned()).collect();
        checker.check(field as u64, pieces, move |found| {
            let _ = answers.send(Found {
                field,
                generation,
                lines,
                words: found,
            });
        });
    }

    /// Shows what the checker found, if the field hasn't changed since.
    fn spell_found(&self, found: &Found) {
        let lines = {
            let view = self.spelling.borrow();
            let state = &view.fields[found.field];
            if state.generation != found.generation {
                return;
            }
            state.lines.clone()
        };
        if lines.row_count() != found.lines.len() {
            return;
        }
        for (i, (text, words)) in found.lines.iter().zip(&found.words).enumerate() {
            let Some(row) = lines.row_data(i) else {
                continue;
            };
            if row.text.as_str() != text {
                continue;
            }
            let words: Vec<SpellWord> = words.iter().map(spell_word).collect();
            if !same_words(&row.words, &words) {
                lines.set_row_data(
                    i,
                    SpellLine {
                        words: ModelRc::new(VecModel::from(words)),
                        ..row
                    },
                );
            }
        }
        if is_sheet(found.field) {
            self.words_lay_out(sheet_place(found.field));
        }
    }

    /// Where field `field`'s misspelt words are in `text`, in bytes: only
    /// lines whose text is still what was checked, so a mark never sits on
    /// the wrong word.
    pub(super) fn spelling_marks(&self, field: usize, text: &str) -> Vec<std::ops::Range<usize>> {
        let view = self.spelling.borrow();
        let Some(state) = view.fields.get(field).filter(|_| view.on()) else {
            return Vec::new();
        };
        let mut marks = Vec::new();
        for line in state.lines.iter() {
            let Ok(start) = usize::try_from(line.start) else {
                continue;
            };
            if text.get(start..start + line.text.len()) != Some(line.text.as_str()) {
                continue;
            }
            for word in line.words.iter() {
                let (Ok(from), Ok(to)) = (usize::try_from(word.start), usize::try_from(word.end))
                else {
                    continue;
                };
                marks.push(start + from..start + to);
            }
        }
        marks
    }

    /// The misspelt word that byte `offset` of field `field` is in or just
    /// after, for the menu key.
    fn spell_word_at(&self, field: i32, offset: i32) -> SpellPlace {
        let none = SpellPlace { line: -1, word: -1 };
        let view = self.spelling.borrow();
        let Some(state) = usize::try_from(field).ok().and_then(|f| view.fields.get(f)) else {
            return none;
        };
        for (l, line) in state.lines.iter().enumerate() {
            let at = offset - line.start;
            if at < 0 || at > to_int(line.text.len()) {
                continue;
            }
            return line
                .words
                .iter()
                .position(|word| word.start <= at && at <= word.end)
                .map_or(none, |w| SpellPlace {
                    line: to_int(l),
                    word: to_int(w),
                });
        }
        none
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::single_range_in_vec_init, reason = "one chord in each word")]
    fn a_chord_inside_a_word_stays_before_the_same_letter() {
        assert_eq!(with_chords("gl[G]owwing", &[2..5], "glowing"), "gl[G]owing");
        assert_eq!(with_chords("[G]wurd", &[0..3], "word"), "[G]word");
        assert_eq!(with_chords("wurdz[D]", &[5..8], "word"), "word[D]");
        assert_eq!(with_chords("mornin", &[], "morning"), "morning");
    }

    #[test]
    fn only_what_differs_is_replaced() {
        assert_eq!(alike_ends("gl[G]owwing", "gl[G]owing"), (7, 3));
        assert_eq!(alike_ends("kitchn", "kitchen"), (5, 1));
        assert_eq!(alike_ends("lanturn", "lantern"), (4, 2));
    }

    #[test]
    fn the_word_typed_starts_after_the_last_space() {
        assert_eq!(word_start("the lant", 8), 4);
        assert_eq!(word_start("we’re", "we’re".len()), 0);
        assert_eq!(word_start("a ", 2), 2);
    }

    #[test]
    fn typing_a_letter_is_typing_but_a_space_or_a_deletion_is_not() {
        assert_eq!(typing_point("the lan", "the lant"), Some(8));
        assert_eq!(typing_point("the lant", "the lant "), None);
        assert_eq!(typing_point("the lant", "the lan"), None);
        assert_eq!(typing_point("ab cd", "abx cd"), Some(3));
        assert_eq!(typing_point("café", "cafés"), Some(6));
        // Text opened or pasted whole is checked whole.
        assert_eq!(typing_point("", "the lanturn"), None);
        assert_eq!(typing_point("the ", "the lanturn"), None);
    }

    fn line(start: i32, text: &str, words: &[&str]) -> SpellLine {
        let words: Vec<SpellWord> = words
            .iter()
            .map(|w| SpellWord {
                start: 0,
                end: to_int(w.len()),
                word: (*w).into(),
                suggestions: ModelRc::default(),
            })
            .collect();
        SpellLine {
            start,
            text: text.into(),
            words: ModelRc::new(VecModel::from(words)),
        }
    }

    fn words(model: &VecModel<SpellLine>) -> Vec<(i32, String, usize)> {
        model
            .iter()
            .map(|l| (l.start, l.text.to_string(), l.words.row_count()))
            .collect()
    }

    #[test]
    fn lines_keep_their_words_when_others_change() {
        let model = VecModel::from(vec![
            line(0, "lanturn", &["lanturn"]),
            line(8, "here", &[]),
            line(13, "medow", &["medow"]),
        ]);
        // A line typed into: its words wait for the checker.
        sync_lines(&model, "lanturn\nhere x\nmedow");
        assert_eq!(
            words(&model),
            [
                (0, "lanturn".into(), 1),
                (8, "here x".into(), 0),
                (15, "medow".into(), 1)
            ]
        );
        // A line added: those after it move down with their words.
        sync_lines(&model, "new\nlanturn\nhere x\nmedow");
        assert_eq!(
            words(&model),
            [
                (0, "new".into(), 0),
                (4, "lanturn".into(), 1),
                (12, "here x".into(), 0),
                (19, "medow".into(), 1)
            ]
        );
    }
}
