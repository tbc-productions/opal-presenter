//! File › Import › Song… and the song editor's Import song…: a window for
//! a song copied from a web page or document, or read from a file. Opal
//! reads it (`library.prepare_song`), with the language model's help when
//! it is on, and shows what it read beside the text as it came. Add song
//! runs `library.add_song`;
//! from the editor, Use song replaces the editor's song instead. The
//! editor's Tidy words opens the same window with the song's words, and
//! Use these words puts the tidied words back, keeping everything else.

use std::time::Duration;

use opal_api::{DraftLine, SongDraft};
use slint::{ComponentHandle, SharedString};

use super::{Operator, spawn};
use crate::editing::sheet;
use crate::{ImportSongModel, ImportSongWindow};
use crate::{pickers, wgpu_bridge};

/// The most characters one edit can add before it counts as a paste,
/// which is read at once; typing is read once it pauses.
const TYPED: usize = 20;
/// How long typing pauses before it is read.
const PAUSE: Duration = Duration::from_millis(1500);

/// The window and what it shows.
pub(super) struct ImportSongView {
    window: ImportSongWindow,
    /// The song editor's item the song replaces, when opened from there.
    replaces: Option<String>,
    /// Tidy words: only the words, which go back to the editor's song.
    tidying: bool,
    /// What was read.
    draft: Option<SongDraft>,
    /// The section labels Opal guessed, which say so on their bands.
    guessed: Vec<String>,
    /// The pasted text's length after the last edit.
    pasted: usize,
    /// Reads typing once it pauses.
    pause: slint::Timer,
    /// Each reading's number; an answer for an older one is let go.
    reading: u64,
}

impl ImportSongView {
    /// The window, for a screenshot.
    #[must_use]
    pub fn window(&self) -> ImportSongWindow {
        self.window.clone_strong()
    }
}

/// Names written in one field: split at commas, semicolons and bars.
fn names(text: &str) -> Vec<String> {
    text.split([',', ';', '|'])
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

fn given(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

impl Operator {
    /// Opens the Import song window, ready for a song; for the song
    /// editor's item `replaces`, when given.
    pub(super) fn open_import_song(&self, replaces: Option<String>) {
        if let Some(view) = &mut *self.import_song.borrow_mut() {
            view.replaces = replaces;
            view.tidying = false;
            self.set_import_mode(view);
            Self::clear_import(view);
            self.show_import_stage(view, 0);
            wgpu_bridge::raise(view.window.window());
            return;
        }
        let window = match ImportSongWindow::new() {
            Ok(window) => window,
            Err(error) => {
                eprintln!("[opal-ui] the Import song window can't be opened: {error}");
                return;
            }
        };
        let scheme = self
            .window
            .global::<crate::Palette<'_>>()
            .get_color_scheme();
        window
            .global::<crate::Palette<'_>>()
            .set_color_scheme(scheme);
        self.set_import_song_texts(&window);
        self.connect_import_song(&window);
        *self.import_words.borrow_mut() = super::words_box::WordsView::default();
        self.connect_words(&window.global::<crate::WordsBox<'_>>(), true);
        self.connect_import_spelling(&window);
        let view = ImportSongView {
            window,
            replaces,
            tidying: false,
            draft: None,
            guessed: Vec::new(),
            pasted: 0,
            pause: slint::Timer::default(),
            reading: 0,
        };
        wgpu_bridge::before_surface_change();
        if let Err(error) = view.window.show() {
            eprintln!("[opal-ui] the Import song window can't be shown: {error}");
            return;
        }
        super::colour_taskbar_icon(&view.window);
        let mut view = view;
        self.set_import_mode(&view);
        Self::clear_import(&mut view);
        self.show_import_stage(&mut view, 0);
        *self.import_song.borrow_mut() = Some(view);
    }

    /// Opens Tidy words for the song editor's song: its words, read with
    /// the language model and shown beside them.
    pub(super) fn tidy_words(&self) {
        let (id, words) = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            (
                draft.item().id.to_string(),
                self.editor_model().get_words_text().to_string(),
            )
        };
        if words.trim().is_empty() {
            return;
        }
        self.open_import_song(Some(id));
        {
            let mut borrowed = self.import_song.borrow_mut();
            let Some(view) = borrowed.as_mut() else {
                return;
            };
            view.tidying = true;
            self.set_import_mode(view);
            view.pasted = words.chars().count();
            view.window
                .global::<ImportSongModel<'_>>()
                .set_pasted(words.as_str().into());
        }
        self.read_import_song(Some(words), None);
    }

    /// The window's title and headings for Import song or Tidy words.
    fn set_import_mode(&self, view: &ImportSongView) {
        let model = view.window.global::<ImportSongModel<'_>>();
        let t = |key: &str| SharedString::from(self.text.text(key));
        let tidying = view.tidying;
        model.set_words_only(tidying);
        model.set_window_title(t(if tidying {
            "tidy-words-title"
        } else {
            "import-song-title"
        }));
        model.set_original_heading(t(if tidying {
            "tidy-words-original"
        } else {
            "import-song-original"
        }));
    }

    fn set_import_song_texts(&self, window: &ImportSongWindow) {
        let model = window.global::<ImportSongModel<'_>>();
        let t = |key: &str| SharedString::from(self.text.text(key));
        model.set_paste_placeholder(t("import-song-paste"));
        model.set_choose_file_text(t("import-song-choose-file"));
        model.set_stop_text(t("import-song-stop"));
        model.set_empty_text(t("import-song-empty"));
        model.set_title_label(t("import-song-field-title"));
        model.set_authors_label(t("import-song-authors"));
        model.set_ccli_label(t("import-song-ccli"));
        model.set_key_label(t("import-song-key"));
        model.set_copyright_label(t("import-song-copyright"));
        model.set_publisher_label(t("import-song-publisher"));
        model.set_topics_label(t("import-song-topics"));
        model.set_verse_order_label(t("import-song-verse-order"));
        model.set_words_heading(t("import-song-words"));
        model.set_label_guessed_text(t("import-song-change-label"));
        model.set_no_words_text(t("import-song-no-words"));
        model.set_cancel_text(t("language-model-cancel"));
    }

    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    fn connect_import_song(&self, window: &ImportSongWindow) {
        let model = window.global::<ImportSongModel<'_>>();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        {
            let with = with.clone();
            model.on_pasted_changed(move || {
                opal_crash::guard(|| with(&Operator::import_pasted_changed));
            });
        }
        {
            let with = with.clone();
            model.on_choose_file(move || opal_crash::guard(|| with(&Operator::import_song_file)));
        }
        {
            let with = with.clone();
            model.on_stop(move || {
                opal_crash::guard(|| {
                    with(&|o| o.dispatch(opal_api::CancelLanguageModel {}.into()));
                });
            });
        }
        {
            let with = with.clone();
            model.on_words_edited(move |text| {
                opal_crash::guard(|| with(&|o| o.import_words_edited(&text)));
            });
        }
        {
            let with = with.clone();
            model.on_cancel(move || opal_crash::guard(|| with(&Operator::close_import_song)));
        }
        model.on_add(move || opal_crash::guard(|| with(&Operator::add_imported_song)));
        let weak = self.this.clone();
        window.window().on_close_requested(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.close_import_song();
                }
                slint::CloseRequestResponse::KeepWindowShown
            })
        });
    }

    /// Empties the window, ready for a song.
    fn clear_import(view: &mut ImportSongView) {
        view.draft = None;
        view.pasted = 0;
        view.reading += 1;
        view.pause.stop();
        view.window
            .global::<ImportSongModel<'_>>()
            .set_pasted(SharedString::new());
    }

    /// Shows `stage`: 0 nothing read, 1 reading, 2 read.
    fn show_import_stage(&self, view: &mut ImportSongView, stage: i32) {
        let model = view.window.global::<ImportSongModel<'_>>();
        let key = if view.tidying {
            "tidy-words-use"
        } else if view.replaces.is_some() {
            "import-song-replace"
        } else {
            "import-song-add"
        };
        model.set_add_text(self.text.text(key).into());
        model.set_stage(stage);
    }

    fn import_pasted_changed(&self) {
        let mut borrowed = self.import_song.borrow_mut();
        let Some(view) = borrowed.as_mut() else {
            return;
        };
        let model = view.window.global::<ImportSongModel<'_>>();
        let text = model.get_pasted().to_string();
        let grew = text.chars().count().saturating_sub(view.pasted);
        view.pasted = text.chars().count();
        if text.trim().is_empty() {
            view.pause.stop();
            view.draft = None;
            view.reading += 1;
            self.show_import_stage(view, 0);
            return;
        }
        if grew > TYPED {
            view.pause.stop();
            drop(borrowed);
            self.read_import_song(Some(text), None);
            return;
        }
        let weak = self.this.clone();
        view.pause
            .start(slint::TimerMode::SingleShot, PAUSE, move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.read_import_song(Some(text.clone()), None);
                    }
                });
            });
    }

    fn import_song_file(&self) {
        let operator = self.rc();
        spawn(async move {
            let window = {
                let view = operator.import_song.borrow();
                let Some(view) = view.as_ref() else { return };
                view.window.as_weak()
            };
            let Some(window) = window.upgrade() else {
                return;
            };
            let text = &operator.text;
            let Some(path) = pickers::open_file(
                &window,
                &text.text("import-song-choose-title"),
                &text.text("import-song-file-kind"),
                &["txt", "rtf", "docx", "pdf"],
            )
            .await
            else {
                return;
            };
            operator.read_import_song(None, Some(path.to_string_lossy().into_owned()));
        });
    }

    /// Reads the song in the file at `path`, for checking the window by
    /// screenshot.
    pub(super) fn dev_import_song(&self, path: &str) {
        self.read_import_song(None, Some(path.to_owned()));
    }

    /// Reads the song in `text` or the file at `path`, and shows it.
    fn read_import_song(&self, text: Option<String>, path: Option<String>) {
        let reading = {
            let mut view = self.import_song.borrow_mut();
            let Some(view) = view.as_mut() else { return };
            view.reading += 1;
            let model = view.window.global::<ImportSongModel<'_>>();
            let polishing = self.language.borrow().ready;
            model.set_busy_text(
                self.text
                    .text(if polishing {
                        "import-song-polishing"
                    } else {
                        "import-song-reading"
                    })
                    .into(),
            );
            model.set_can_stop(polishing);
            let reading = view.reading;
            self.show_import_stage(view, 1);
            reading
        };
        let operator = self.rc();
        spawn(async move {
            let shown = path.clone();
            let from_file = path.is_some();
            let read = operator
                .core
                .ask(opal_api::PrepareSong { text, path })
                .await;
            let mut borrowed = operator.import_song.borrow_mut();
            let Some(view) = borrowed.as_mut() else {
                return;
            };
            if view.reading != reading {
                return;
            }
            match read {
                Ok(draft) => {
                    // A file's text goes in the original text, to change
                    // like pasted text.
                    if from_file {
                        let text: Vec<&str> =
                            draft.source.iter().map(|line| line.text.as_str()).collect();
                        let text = text.join("\n");
                        view.pasted = text.chars().count();
                        view.window
                            .global::<ImportSongModel<'_>>()
                            .set_pasted(text.into());
                    }
                    view.draft = Some(draft);
                    operator.show_import_draft(view);
                    operator.show_import_stage(view, 2);
                }
                Err(error) => {
                    let stage = if view.draft.is_some() { 2 } else { 0 };
                    operator.show_import_stage(view, stage);
                    let message = match (&shown, &error) {
                        (Some(file), opal_api::ApiError::FileError { problem, .. }) => {
                            let file = std::path::Path::new(file)
                                .file_name()
                                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                            operator.text.text_with(
                                "import-song-unreadable",
                                &[("file", &file), ("problem", problem)],
                            )
                        }
                        _ => crate::text::error(&operator.text, &error),
                    };
                    drop(borrowed);
                    operator.show_message(&message, true);
                }
            }
        });
    }

    fn show_import_draft(&self, view: &mut ImportSongView) {
        let Some(draft) = &view.draft else { return };
        let model = view.window.global::<ImportSongModel<'_>>();
        let join = |values: &[String]| values.join(", ");
        model.set_title(draft.title.text().into());
        model.set_authors(join(&draft.authors).into());
        model.set_ccli(draft.ccli.clone().unwrap_or_default().into());
        model.set_key(draft.key.clone().unwrap_or_default().into());
        model.set_copyright(draft.copyright.clone().unwrap_or_default().into());
        model.set_publisher(draft.publisher.clone().unwrap_or_default().into());
        model.set_topics(join(&draft.topics).into());
        model.set_verse_order(draft.verse_order.clone().unwrap_or_default().into());
        model.set_problem(
            draft
                .model_problem
                .as_ref()
                .map_or_default(|problem| {
                    self.text
                        .text_with("import-song-model-problem", &[("problem", problem)])
                })
                .into(),
        );
        self.show_import_source(view);
        self.show_import_words(view);
    }

    /// How many lines of the original text weren't used.
    fn show_import_source(&self, view: &ImportSongView) {
        let Some(draft) = &view.draft else { return };
        let unused = draft
            .source
            .iter()
            .filter(|line| !line.used && !line.text.trim().is_empty())
            .count();
        let words = if unused == 0 {
            String::new()
        } else {
            self.text
                .text_with("import-song-unused", &[("count", &unused.to_string())])
        };
        view.window
            .global::<ImportSongModel<'_>>()
            .set_unused_text(words.into());
    }

    /// The words, as the song editor's sheet has them: each section's
    /// label on a line, then its slides with an empty line between.
    fn show_import_words(&self, view: &mut ImportSongView) {
        let Some(draft) = &view.draft else { return };
        let sections: Vec<(String, Vec<String>)> = draft
            .sections
            .iter()
            .map(|section| {
                let slides = section
                    .slides
                    .iter()
                    .map(|slide| {
                        slide
                            .iter()
                            .map(DraftLine::text)
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .collect();
                (section.label.clone(), slides)
            })
            .collect();
        view.guessed = draft
            .sections
            .iter()
            .filter(|section| section.label_change.is_some())
            .map(|section| section.label.clone())
            .collect();
        let text = sheet::render(&sections);
        // Laid out once the sheet says it is shown.
        self.import_words.borrow_mut().bands = self.import_bands(&view.guessed, &text);
        let model = view.window.global::<ImportSongModel<'_>>();
        model.set_has_words(!text.trim().is_empty());
        model.set_words(text.into());
    }

    /// Whether `line` of the words is a section's label.
    pub(super) fn import_heading(&self, line: &str) -> bool {
        self.editor_names().type_of(line).is_some()
            || opal_import::copied::heading(sheet::clean(line)).is_some()
    }

    /// The bands behind the labels in `text`: their lines, colours and
    /// steps, and whether Opal guessed them.
    fn import_bands(&self, guessed: &[String], text: &str) -> Vec<(usize, i32, i32, bool)> {
        sheet::line_marks(text, &|line| self.import_heading(line))
            .iter()
            .zip(text.split('\n'))
            .enumerate()
            .filter(|(_, (mark, _))| mark.heading)
            .map(|(n, (_, line))| {
                let label = sheet::clean(line);
                let (colour, step) = opal_import::copied::heading(label).map_or(
                    (super::editor::colour_of("other"), 0),
                    |(kind, number)| {
                        let step = number
                            .and_then(|n| n.parse::<i32>().ok())
                            .map_or(0, |n| (n - 1).max(0));
                        (super::editor::colour_of(kind.as_str()), step)
                    },
                );
                let was_guessed = guessed.iter().any(|g| g.eq_ignore_ascii_case(label));
                (n, colour, step, was_guessed)
            })
            .collect()
    }

    /// The words were typed in.
    fn import_words_edited(&self, text: &str) {
        let guessed = {
            let view = self.import_song.borrow();
            let Some(view) = view.as_ref() else { return };
            view.window
                .global::<ImportSongModel<'_>>()
                .set_has_words(!text.trim().is_empty());
            view.guessed.clone()
        };
        let bands = self.import_bands(&guessed, text);
        self.words_bands(super::words_box::IMPORT_SHEET, bands);
    }

    /// The words in the window as sections and slides.
    fn import_sections(&self, text: &str) -> Vec<opal_api::DraftSection> {
        sheet::parse(text, &|line| self.import_heading(line))
            .into_iter()
            .filter(|block| block.heading.is_some() || !block.slides.is_empty())
            .map(|block| opal_api::DraftSection {
                label: block
                    .heading
                    .map_or_else(String::new, |h| sheet::clean(&h).to_owned()),
                label_change: None,
                slides: block
                    .slides
                    .iter()
                    .map(|slide| slide.lines().map(DraftLine::plain).collect())
                    .collect(),
            })
            .collect()
    }

    /// The song as the window now has it: the fields as typed, and the
    /// words.
    fn imported_song(&self, view: &ImportSongView) -> Option<SongDraft> {
        let mut song = view.draft.clone()?;
        let model = view.window.global::<ImportSongModel<'_>>();
        song.sections = self.import_sections(&model.get_words());
        let title = model.get_title().to_string();
        if title.trim() != song.title.text().trim() {
            song.title = DraftLine::plain(title.trim());
        }
        song.authors = names(&model.get_authors());
        song.ccli = given(&model.get_ccli());
        song.key = given(&model.get_key());
        song.copyright = given(&model.get_copyright());
        song.publisher = given(&model.get_publisher());
        song.topics = names(&model.get_topics());
        song.verse_order = given(&model.get_verse_order());
        Some(song)
    }

    /// Add song (or, from the editor, Use song or Use these words).
    fn add_imported_song(&self) {
        if self.use_tidied_words() {
            return;
        }
        let (song, replaces) = {
            let view = self.import_song.borrow();
            let Some(view) = view.as_ref() else { return };
            (self.imported_song(view), view.replaces.clone())
        };
        let Some(song) = song else { return };
        if let Some(id) = replaces {
            let editing = self
                .editor
                .borrow()
                .draft
                .as_ref()
                .is_some_and(|draft| draft.item().id.to_string() == id);
            let output = opal_import::copied::song(
                &mut opal_import::Importer::new(opal_import::Ids::random()),
                &song,
            );
            match output.items.into_iter().next() {
                Some(imported) if editing => {
                    self.replace_in_editor(imported.item);
                    self.close_import_song();
                    self.show_message(&self.text.text("import-song-replaced"), false);
                }
                _ => self.show_message(&self.text.text("import-song-editor-gone"), true),
            }
            return;
        }
        let title = song.title.text();
        let operator = self.rc();
        spawn(async move {
            match operator.core.dispatch(opal_api::AddSong { song }).await {
                Ok(_) => {
                    operator.close_import_song();
                    operator.show_message(
                        &operator
                            .text
                            .text_with("import-song-added", &[("title", &title)]),
                        false,
                    );
                }
                Err(error) => operator.show_error(&error),
            }
        });
    }

    /// Tidy words' Use these words: the words go back in the editor, as
    /// one step for Undo. Whether the window was Tidy words.
    fn use_tidied_words(&self) -> bool {
        let (words, id) = {
            let view = self.import_song.borrow();
            let Some(view) = view.as_ref().filter(|view| view.tidying) else {
                return false;
            };
            (
                view.window
                    .global::<ImportSongModel<'_>>()
                    .get_words()
                    .to_string(),
                view.replaces.clone(),
            )
        };
        let editing = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .is_some_and(|draft| Some(draft.item().id.to_string()) == id);
        if !editing {
            self.show_message(&self.text.text("import-song-editor-gone"), true);
            return true;
        }
        self.close_import_song();
        self.replace_editor_words(&words);
        self.show_message(&self.text.text("tidy-words-done"), false);
        true
    }

    /// Closes the window, stopping any reading under way.
    pub(super) fn close_import_song(&self) {
        let Some(view) = self.import_song.borrow_mut().take() else {
            return;
        };
        view.pause.stop();
        let _ = view.window.hide();
        self.import_words.borrow_mut().place = -1;
        wgpu_bridge::before_surface_change();
        slint::Timer::single_shot(Duration::ZERO, move || opal_crash::guard(|| drop(view)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_split_at_commas_semicolons_and_bars() {
        assert_eq!(
            names("Matt Redman, Jonas Myrin; Someone | Else ,"),
            ["Matt Redman", "Jonas Myrin", "Someone", "Else"]
        );
    }
}
