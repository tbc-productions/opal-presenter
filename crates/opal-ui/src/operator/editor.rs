//! The editor window: the item the core says is open (`editor.open`), as
//! a draft the person changes, saved whole with `library.save_item`.
//!
//! The window opens (or comes to the front) when the core opens an item,
//! and closes when it closes one. Closing the window, or Cancel, asks first
//! when there are changes: save them, discard them, or keep editing.
//!
//! The draft lives here until it is saved, like text typed into any field.
//! Everything else goes through the command bus: opening and closing the
//! editor, saving, and reading items and styles from the library.

use std::collections::BTreeMap;

use opal_api::{
    ApiError, CloseEditor, Event, GetEditorState, GetItem, GetItemTheme, GetLibraryState,
    IssueSeverity, ItemDetails, ItemIssue, OpenEditor, SaveItem, Search,
};
use opal_model::style::{StyleSources, resolve_marks};
use opal_model::text::Caps;
use opal_model::validate::Severity;
use opal_model::{
    AuthorRole, Item, LanguageTag, LibraryManifest, MarkProperty, Marks, SectionType,
    StyleDefinition, StyleId,
};
use serde_json::json;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::history::Place;
use super::{Operator, spawn, strings};
use crate::editing::draft::{Draft, NameProblem, OrderProblems, SheetOf};
use crate::editing::lines::{self, FormatChange, MarkValue};
use crate::editing::lists::{self, SongList};
use crate::editing::places;
use crate::editing::sheet::{self, Names};
use crate::pickers;
use crate::{EditorAuthor, EditorBook, EditorIssue, EditorTab, text};

/// A slide drawn beside the words: its place (section, slide, part), the
/// words it was drawn from and the draft's revision.
type PictureKey = ((usize, usize, usize), String, u64);

/// Keys offered for songs and arrangements, majors then minors.
pub const KEYS: &[&str] = &[
    "C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B", "Cm", "C#m", "Dm", "Ebm",
    "Em", "Fm", "F#m", "Gm", "G#m", "Am", "Bbm", "Bm",
];

/// Section types, in the order the type list offers them.
pub(super) const SECTION_TYPES: &[&str] = &[
    "verse",
    "chorus",
    "pre-chorus",
    "bridge",
    "intro",
    "ending",
    "tag",
    "instrumental",
    "other",
];

const ROLES: &[&str] = &["words", "music", "words-and-music", "translation"];

/// The on/off marks a style can set, in the order the Formatting tab shows
/// them.
const FLAGS: [MarkProperty; 6] = [
    MarkProperty::Bold,
    MarkProperty::Italic,
    MarkProperty::Underline,
    MarkProperty::Strikethrough,
    MarkProperty::Superscript,
    MarkProperty::Subscript,
];

/// The draft at one step of the editor's Undo and Redo: the item, and
/// where each sheet's selection was.
pub(super) struct Snapshot {
    item: Item,
    cursor: [(usize, usize); 3],
}

/// Where the words' selection goes after Undo or Redo.
pub(super) struct Undone {
    /// The selection in the words: the anchor and the cursor.
    pub(super) selection: (usize, usize),
    /// Whether the words themselves changed.
    pub(super) words_changed: bool,
}

/// What the panel is showing.
#[derive(Default)]
pub(super) struct EditorView {
    /// The item the core says is open.
    pub(super) id: Option<String>,
    /// The service entry whose own words are being changed, when the
    /// editor changes those rather than the library's item.
    pub(super) entry: Option<String>,
    pub(super) draft: Option<Draft>,
    /// What the library said about the item when it was loaded, shown
    /// until the first change.
    pub(super) loaded_issues: Option<Vec<ItemIssue>>,
    banner: Banner,
    /// The selected arrangement and translation.
    pub(super) variation: usize,
    pub(super) translation: usize,
    /// Each sheet's selection: the anchor and the cursor, as byte offsets.
    cursor: [(usize, usize); 3],
    /// The slide the words' cursor is in, as last shown beside them: its
    /// section, slide and line.
    place: Option<(usize, usize, usize)>,
    /// Every change to the draft since it was opened, for Undo and Redo:
    /// typing, formatting, details and how slides look alike.
    pub(super) history: super::theme_editor::History<Snapshot>,
    /// How sections are named in sheets.
    pub names: Names,
    /// The library's styles, for the style list and previews.
    pub(super) styles: BTreeMap<StyleId, StyleDefinition>,
    /// Events up to this revision came from this editor's own save.
    pub(super) saved_revision: u64,
    /// An order typed with a tag that names no section, kept as typed
    /// (with its arrangement) until it is put right; the item can't be
    /// saved meanwhile.
    pub(super) typed_order: Option<(usize, String)>,
    /// Names typed at once, waiting on the question about adding them all:
    /// the list, the names, an author's role and a songbook's number.
    pending_names: Option<(SongList, Vec<String>, Option<AuthorRole>, String)>,
    /// The names the library's songs use, by list, for suggesting.
    pub(super) known: BTreeMap<String, Vec<String>>,
    /// The themes the item may choose, for the theme list (and the one it
    /// has chosen, whatever its use).
    pub(super) themes: Vec<(opal_model::ItemId, String)>,
    /// Every theme's title, for naming the library's default.
    theme_titles: Vec<(opal_model::ItemId, String)>,
    /// The theme the item is shown with (`None`: Opal's built-in one), for
    /// the slide beside the words.
    pub(super) theme: Option<(Item, opal_model::theme::ThemeSource)>,
    /// The page to show once the item opening has loaded (History, when
    /// History… opened it).
    pub(super) wanted_tab: Option<i32>,
    /// The Theme tab's own state.
    pub(super) theme_editor: super::theme_editor::ThemeEditorView,
    /// The slide properties' own state.
    pub(super) slide: super::slide_props::SlideView,
    /// Draws the Arrangements page's slide once typing pauses.
    pub(super) arrangement_timer: std::rc::Rc<slint::Timer>,
    /// The Translations page's own state.
    pub(super) translations: super::translations::TranslationView,
    /// The Details page's own state.
    pub(super) details: super::details::DetailsView,
    /// The ribbon's own state.
    pub(super) ribbon: super::ribbon::RibbonView,
    /// The loop editor's own state.
    pub(super) looping: super::loop_editor::LoopView,
    /// What date fields show: the open service's date, or the next
    /// service day.
    pub(super) fields: opal_model::text::FieldValues,
    /// The slide last drawn beside the words, the words it was drawn from
    /// and the draft's revision then, so it is drawn again whenever any of
    /// them changes: the words, their formatting or the slide's properties.
    picture_of: Option<PictureKey>,
    /// The words have had the keyboard since the item opened, so a new
    /// section goes at the caret's line rather than at the end.
    pub(super) caret_in_words: bool,
    /// While a style is previewed on the selection: the draft as it was,
    /// to put back when the pointer leaves the gallery.
    style_peek: Option<Item>,
    /// How long the words were at the last edit, to tell pasting (many
    /// characters at once) from typing.
    words_len: usize,
    /// While words are being typed, the slide is drawn once typing pauses
    /// (drawing it takes longer than a key): the slide and words to draw.
    picture_due: Option<PictureKey>,
    picture_timer: std::rc::Rc<slint::Timer>,
    /// Whether the editor window is showing.
    pub(super) window_shown: bool,
    /// Close the window once the draft is saved (Save, or Save in the
    /// question asked before closing).
    pub(super) close_after_save: bool,
    /// A start or end time that couldn't be read, said under the times.
    pub(super) media_problem: String,
    /// A picture item's picture, for choosing its focal point: the item
    /// and asset it is of, and the picture if it could be read.
    #[allow(clippy::type_complexity, reason = "a cache with its key")]
    pub(super) media_picture: Option<(
        (opal_model::ItemId, opal_model::AssetRef),
        Option<slint::Image>,
    )>,
    /// How chords are shown on this computer.
    pub(super) chords: opal_api::ChordSettings,
    /// The theme's size for the words at the cursor, in points, which the
    /// words' own size is shown and typed against.
    words_points: f64,
}

impl EditorView {
    /// Sheet `place`'s selection: its anchor and cursor, in bytes.
    pub(super) fn cursor_of(&self, place: usize) -> (usize, usize) {
        self.cursor[place.min(2)]
    }

    /// The slide the words' cursor is in: its section, slide and line.
    pub(super) const fn slide_place(&self) -> Option<(usize, usize, usize)> {
        self.place
    }

    /// Draws the slide beside the words again next time, even if neither
    /// the slide nor the words changed (how it looks did).
    pub(super) fn forget_picture(&mut self) {
        self.picture_of = None;
    }

    /// Notes a change just made to the draft, which was `before`, as a
    /// step for Undo. Changes with the same `run` close together (typing
    /// in one field, dragging one slider) are one step; an empty `run` is
    /// always a step of its own.
    pub(super) fn record(&mut self, run: String, before: Item) {
        if self
            .draft
            .as_ref()
            .is_some_and(|draft| *draft.item() != before)
        {
            let cursor = self.cursor;
            self.history.record(
                run,
                Snapshot {
                    item: before,
                    cursor,
                },
            );
        }
    }

    /// Whether the open item shows in the details dialog rather than the
    /// editor window.
    /// Whether the open item has a History page: a library item, not a
    /// service entry's own copy.
    pub(super) const fn has_history(&self) -> bool {
        self.entry.is_none() && self.id.is_some() && self.draft.is_some()
    }

    pub(super) fn in_dialog(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| super::item_details::in_dialog(d.item().kind().as_str()))
    }

    /// What the details dialog says under the item's details: why it can't
    /// be saved or changed, or what happened to it meanwhile; and whether
    /// that is a problem.
    pub(super) fn dialog_message(&self, text: &opal_i18n::Localiser) -> (String, bool) {
        let Some(draft) = &self.draft else {
            return (String::new(), false);
        };
        match &self.banner {
            Banner::Info(message) => return (message.clone(), false),
            Banner::ChangedOutside => return (text.text("editor-changed-outside"), false),
            Banner::Deleted => return (text.text("editor-deleted"), false),
            Banner::None | Banner::Discard { .. } => {}
        }
        if !self.media_problem.is_empty() {
            return (self.media_problem.clone(), true);
        }
        if draft.has_errors() {
            let errors = draft
                .issues()
                .iter()
                .filter(|issue| issue.problem.severity() == Severity::Error)
                .count();
            return (
                text.text_with("editor-cant-save", &[("count", &errors.to_string())]),
                true,
            );
        }
        (String::new(), false)
    }
}

/// The words' size when no theme says, in points (7.5% of the height).
const DEFAULT_WORDS_POINTS: f64 = 60.75;

/// What the Words tab's quick buttons put in at the cursor.
#[derive(Debug, Clone, Copy)]
enum Insert {
    /// A new slide in the section.
    Slide,
    /// An optional break: where a slide may be split.
    Break,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Banner {
    #[default]
    None,
    /// The item can't be edited here (newer version, or a kind Opal doesn't
    /// edit yet).
    Info(String),
    /// It changed somewhere else while it had changes here.
    ChangedOutside,
    /// It was deleted.
    Deleted,
    /// The core opened another item (or closed this one) while this one had
    /// changes: discard them, or go back to it.
    Discard { title: String, previous: String },
}

/// How much of the panel to show again after a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shown {
    /// Only the status and problems: what was typed is already showing.
    Status,
    Details,
    Words,
    Arrangements,
    Translations,
    Everything,
}

impl Operator {
    #[allow(clippy::too_many_lines, reason = "one line per text")]
    pub(super) fn set_editor_texts(&self) {
        let text = &self.text;
        let model = self.editor_model();
        let t = |id: &str| SharedString::from(text.text(id));
        model.set_empty_text(t("editor-nothing-open"));
        model.set_save_text(t("editor-save"));
        model.set_revert_text(t("editor-revert"));
        model.set_close_text(t("editor-close"));
        model.set_more_text(t("editor-more"));
        model.set_tabs_label(t("editor-tabs"));
        model.set_issues_label(t("editor-issues"));
        model.set_title_label(t("editor-title"));
        model.set_notes_label(t("editor-field-notes"));
        model.set_favourite_text(t("editor-favourite"));
        model.set_theme_use_label(t("editor-theme-use"));
        model.set_theme_uses(strings(
            opal_model::theme::ThemeUse::ALL
                .iter()
                .map(|use_for| text.text(&format!("theme-use-{}", use_for.name())))
                .collect(),
        ));
        model.set_countdown_modes(strings(vec![
            text.text("editor-countdown-until-mode"),
            text.text("editor-countdown-length-mode"),
            text.text("editor-countdown-clock-mode"),
        ]));
        model.set_countdown_mode_label(t("editor-countdown-mode"));
        model.set_countdown_until_label(t("editor-countdown-until"));
        model.set_countdown_length_label(t("editor-countdown-length"));
        model.set_countdown_length_problem(t("editor-countdown-length-problem"));
        model.set_countdown_heading_label(t("editor-countdown-heading"));
        model.set_countdown_finished_label(t("editor-countdown-finished"));
        model.set_countdown_finished_help(t("editor-countdown-finished-help"));
        model.set_authors_label(t("editor-field-authors"));
        model.set_author_role_label(t("editor-author-role"));
        model.set_copyright_label(t("editor-field-copyright"));
        model.set_ccli_label(t("editor-field-ccli"));
        model.set_key_label(t("editor-field-key"));
        model.set_cover_label(t("editor-field-cover"));
        model.set_covers(strings(vec![
            text.text("editor-cover-default"),
            text.text("editor-cover-show"),
            text.text("editor-cover-hide"),
        ]));
        model.set_tempo_label(t("editor-field-tempo"));
        model.set_songbooks_label(t("editor-field-songbooks"));
        model.set_songbook_entry_label(t("editor-songbook-entry"));
        model.set_topics_label(t("editor-field-topics"));
        model.set_remove_text(t("editor-remove"));
        model.set_words_label(t("editor-tab-words"));
        model.set_sheet_help(t("editor-sheet-help"));
        model.set_help_text(t("editor-help"));
        model.set_slide_picture_label(t("editor-slide-picture"));
        model.set_sample_label(t("editor-sample-colour"));
        model.on_sample_at(|picture, x, y| colour_at(&picture, x, y).into());
        model.set_words_width_label(t("editor-words-width"));
        model.set_insert_type_label(t("editor-insert-type"));
        model.set_insert_section_text(t("editor-insert-section"));
        model.set_section_numbering_label(t("command-editor-toggle-section-numbering"));
        model.set_new_slide_text(t("editor-new-slide"));
        model.set_optional_break_text(t("editor-optional-break"));
        model.set_tidy_words_text(t("tidy-words-tip"));
        model.set_date_text(t("editor-insert-date"));
        model.set_section_heading_label(t("editor-section-heading"));
        model.set_section_type_label(t("editor-section-type"));
        model.set_section_id_label(t("editor-section-name"));
        model.set_format_label(t("editor-format"));
        model.set_undo_text(t("editor-undo"));
        model.set_redo_text(t("editor-redo"));
        model.set_bold_text(t("editor-bold"));
        model.set_italic_text(t("editor-italic"));
        model.set_underline_text(t("editor-underline"));
        model.set_strikethrough_text(t("editor-strikethrough"));
        model.set_all_caps_text(t("editor-all-caps"));
        model.set_small_caps_text(t("editor-small-caps"));
        model.set_clear_formatting_text(t("editor-clear-formatting"));
        model.set_cancel_text(t("editor-cancel"));
        model.set_pages_label(t("editor-pages"));
        model.set_guard_heading(t("editor-guard-heading"));
        model.set_discard_text(t("editor-guard-dont-save"));
        model.set_verse_order_label(t("editor-verse-order"));
        model.set_verse_order_help(t("editor-verse-order-help"));
        model.set_window_title(t("app-name"));
        model.set_song_information_label(t("editor-song-information"));
        model.set_alternative_titles_label(t("editor-field-alternate-titles"));
        model.set_add_text(t("editor-add"));
        model.set_add_all_text(t("editor-add-all"));
        model.set_section_label(t("editor-section"));
        model.set_theme_label(t("editor-theme"));
        model.set_superscript_text(t("editor-superscript"));
        model.set_subscript_text(t("editor-subscript"));
        model.set_styles_label(t("editor-styles"));
        model.set_add_to_order_text(t("editor-add-to-order"));
        model.set_export_openlyrics_text(t("editor-export-openlyrics"));
        model.set_export_package_text(t("editor-export-package"));
        model.set_export_theme_text(t("editor-export-theme"));
        model.set_import_song_text(t("editor-import-song"));
        model.set_import_copied_text(t("editor-import-copied-song"));
        model.set_import_theme_text(t("editor-import-theme"));
        drop(model);
        self.set_theme_editor_texts();
        self.set_slide_texts();
        self.set_ribbon_texts();
        self.set_arrangement_texts();
        self.set_translation_texts();
        self.set_detail_texts();
        let model = self.editor_model();
        model.set_style_preview_label(t("editor-style-preview-label"));
        model.set_colour_label(t("editor-mark-text-colour"));
        model.set_highlight_label(t("editor-mark-highlight"));
        model.set_colour_hint(t("editor-mark-colour-hint"));
        model.set_size_label(t("editor-mark-size"));
        model.set_points_unit(t("unit-points"));
        model.set_size_hint(t("editor-mark-size-hint"));
        model.set_font_label(t("editor-mark-font"));
        model.set_flag_labels(strings(vec![
            text.text("editor-bold"),
            text.text("editor-italic"),
            text.text("editor-underline"),
            text.text("editor-strikethrough"),
            text.text("editor-mark-superscript"),
            text.text("editor-mark-subscript"),
        ]));
        model.set_flag_choices(strings(vec![
            text.text("editor-mark-unset"),
            text.text("editor-mark-on"),
            text.text("editor-mark-off"),
        ]));
        let mut roles = vec![text.text("editor-role-none")];
        roles.extend(
            ROLES
                .iter()
                .map(|role| text.text(&format!("editor-role-{role}"))),
        );
        model.set_roles(strings(roles));
        self.editor.borrow_mut().names = Names {
            types: SECTION_TYPES
                .iter()
                .map(|t| ((*t).to_owned(), text.text(&format!("editor-type-{t}"))))
                .collect(),
        };
    }

    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    pub(super) fn connect_editor(&self) {
        let model = self.editor_model();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        // `on!(on_x, |a, b| o => body)` runs `body` with the operator as `o`
        // when the callback `x` is called with `a` and `b`.
        macro_rules! on {
            ($setter:ident, |$($arg:ident),*| $o:ident => $body:expr) => {{
                let with = with.clone();
                model.$setter(move |$($arg),*| {
                    opal_crash::guard(|| {
                        with(&|$o: &Operator| {
                            $body;
                        });
                    });
                });
            }};
        }

        on!(on_save, | | o => {
            o.editor.borrow_mut().close_after_save = true;
            o.editor_save();
        });
        on!(on_revert, | | o => o.editor_reload());
        on!(on_undo, | | o => { o.editor_undo_redo(false); });
        on!(on_redo, | | o => { o.editor_undo_redo(true); });
        on!(on_close, | | o => o.editor_cancel());
        on!(on_cancel, | | o => o.editor_cancel());
        on!(on_guard_chosen, |choice| o => o.editor_guard(choice));
        on!(on_verse_order_edited, |arrangement, typed| o => o.editor_verse_order(arrangement, &typed));
        on!(on_menu_chosen, |action| o => o.editor_menu(&action));

        on!(on_banner_clicked, |button| o => o.editor_banner(button));
        on!(on_tab_chosen, |index| o => o.editor_tab(index));
        on!(on_issue_clicked, |index| o => o.editor_issue(index));
        on!(on_title_edited, |title| o => {
            o.edit_run("title", Shown::Status, |draft| draft.set_title(&title));
            o.editor_model().set_heading(title.clone());
            o.show_editor_title();
        });
        on!(on_text_edited, |field, value| o => o.editor_text(&field, &value));
        on!(on_countdown_mode_chosen, |mode| o => o.countdown_mode_chosen(mode));
        // The model is told too: the box is made afresh (from the model)
        // each time its page comes back.
        on!(on_favourite_toggled, |on| o => {
            o.edit(Shown::Status, |draft| draft.set_favourite(on));
            o.editor_model().set_favourite(on);
        });
        on!(on_theme_use_chosen, |index| o => {
            if let Some(use_for) = usize::try_from(index)
                .ok()
                .and_then(|i| opal_model::theme::ThemeUse::ALL.get(i).copied())
            {
                o.edit(Shown::Status, |draft| draft.set_theme_use(use_for));
                o.editor_model().set_theme_use(index);
                // The sample follows: a passage for a Bible theme.
                o.show_editor(Shown::Everything);
            }
        });
        on!(on_key_chosen, |index| o => {
            let key = key_at(index);
            o.edit(Shown::Status, |draft| draft.change_song(|core| core.key = key));
        });
        on!(on_cover_chosen, |index| o => {
            let cover = match index {
                1 => Some(true),
                2 => Some(false),
                _ => None,
            };
            o.edit(Shown::Status, |draft| draft.set_song_cover(cover));
        });
        on!(on_list_add, |list, typed, role, entry| o => {
            o.editor_list_add(&list, &typed, role, &entry);
        });
        on!(on_list_remove, |list, index| o => {
            if let Some(list) = SongList::from_name(&list) {
                o.edit(Shown::Details, |draft| draft.remove_from_list(list, to_index(index)));
            }
        });
        on!(on_author_role_chosen, |index, role| o => {
            let role = role_at(role);
            o.edit(Shown::Status, |draft| draft.set_author_role(to_index(index), role));
        });
        on!(on_songbook_entry_edited, |index, entry| o => {
            o.edit(Shown::Status, |draft| draft.set_songbook_entry(to_index(index), &entry));
        });
        on!(on_list_typed, |list, typed| o => o.editor_list_typed(&list, &typed));
        on!(on_multiple_chosen, |add| o => o.editor_multiple(add));

        on!(on_sheet_edited, |place, value| o => o.editor_sheet_edited(place, &value));
        on!(on_sheet_cursor, |place, anchor, cursor| o => o.editor_cursor(place, anchor, cursor));
        on!(on_insert_section, |kind| o => o.editor_insert_section(to_index(kind)));
        on!(on_section_numbering_toggled, | | o => {
            o.dispatch(opal_api::ToggleSectionNumbering {}.into());
        });
        on!(on_insert_slide, | | o => o.editor_insert(Insert::Slide));
        on!(on_insert_break, | | o => o.editor_insert(Insert::Break));
        on!(on_tidy_words, | | o => o.tidy_words());
        on!(on_format, |place, change| o => o.editor_format(place, &change));
        on!(on_style_peek, |index| o => o.editor_style_peek(index));
        on!(on_check_clipboard, | | o => o.editor_check_clipboard());
        on!(on_format_value, |place, property, value| o => {
            o.editor_format_value(place, &property, &value);
        });
        on!(on_theme_chosen, |index| o => o.editor_theme_chosen(index));
        on!(on_section_heading_edited, |section, heading| o => {
            o.editor_section_heading(to_index(section), &heading);
        });
        on!(on_section_type_chosen, |section, choice| o => {
            o.editor_section_type(to_index(section), choice);
        });
        on!(on_section_renamed, |section, id| o => {
            let result = o.editor_try(|draft| draft.rename_section(to_index(section), &id));
            o.name_result(result, Shown::Words);
        });

        on!(on_variation_chosen, |index| o => {
            o.editor.borrow_mut().variation = to_index(index);
            o.show_editor(Shown::Arrangements);
        });
        on!(on_order_tag_added, |arrangement, index| o => o.editor_order_tag(arrangement, index));
        on!(on_order_pill_added, |arrangement, tag| o => {
            o.editor_order_pills(arrangement, |tags| tags.push(tag.to_string()));
        });
        on!(on_order_pill_removed, |arrangement, index| o => {
            o.editor_order_pills(arrangement, |tags| {
                if to_index(index) < tags.len() {
                    tags.remove(to_index(index));
                }
            });
        });
        on!(on_order_pill_moved, |arrangement, from, to| o => {
            o.editor_order_pills(arrangement, |tags| {
                let (from, to) = (to_index(from), to_index(to));
                if from < tags.len() {
                    let tag = tags.remove(from);
                    tags.insert(to.min(tags.len()), tag);
                }
            });
        });
        on!(on_variation_key_chosen, |choice| o => {
            let index = o.editor.borrow().variation;
            let key = key_at(choice);
            o.edit(Shown::Arrangements, |draft| draft.set_variation_key(index, key));
        });
        on!(on_languages_chosen, |first, second| o => o.editor_languages(first, second));

        on!(on_flag_chosen, |flag, choice| o => {
            if let Some(property) = usize::try_from(flag).ok().and_then(|f| FLAGS.get(f)) {
                let value = match choice {
                    1 => Some(true),
                    2 => Some(false),
                    _ => None,
                };
                o.edit(Shown::Status, |draft| {
                    draft.change_style(|marks| lines::set_flag(marks, *property, value));
                });
                o.show_style();
            }
        });
    }

    // Following the core -----------------------------------------------------

    /// Reads which item is open, and opens it.
    pub(super) async fn refresh_editor(&self) {
        if let Ok(state) = self.core.ask(GetEditorState {}).await {
            self.editor_opened(state.id, state.entry).await;
        }
    }

    /// Follows an event that concerns the editor. `revision` is the
    /// event's.
    pub(super) async fn editor_event(&self, event: &Event, revision: u64) {
        match event {
            Event::EditorChanged { id, entry } => {
                self.editor_opened(id.clone(), entry.clone()).await;
            }
            Event::EditorRequested { id, request } => self.editor_request(id, request),
            Event::ChordsChanged { chords } => self.editor_chords(*chords),
            Event::LibraryItemChanged { id, kind, .. }
            | Event::LibraryItemAdded { id, kind, .. } => {
                if kind == "style" {
                    self.load_styles().await;
                }
                let (open, ours) = {
                    let view = self.editor.borrow();
                    (
                        // A service entry's own words don't follow the
                        // library's.
                        view.id.as_ref() == Some(id) && view.entry.is_none(),
                        revision <= view.saved_revision,
                    )
                };
                if !open || ours {
                    return;
                }
                let changed = self
                    .editor
                    .borrow()
                    .draft
                    .as_ref()
                    .is_some_and(Draft::has_changes);
                if changed {
                    self.editor.borrow_mut().banner = Banner::ChangedOutside;
                    self.show_editor(Shown::Status);
                } else {
                    self.editor_load().await;
                }
            }
            Event::LibraryItemRemoved { id, .. } => {
                if self.editor.borrow().id.as_ref() == Some(id) {
                    self.editor.borrow_mut().banner = Banner::Deleted;
                    self.show_editor(Shown::Status);
                }
            }
            Event::LibraryOpened { .. } => self.load_styles().await,
            Event::LibraryThemesChanged { .. } | Event::ThemeLevelChanged { .. } => {
                self.editor_retheme().await;
                self.show_detail_cards();
            }
            _ => {}
        }
    }

    async fn editor_opened(&self, id: Option<String>, entry: Option<String>) {
        let (same, changed, previous, title) = {
            let view = self.editor.borrow();
            let changed = view.draft.as_ref().is_some_and(Draft::has_changes);
            (
                view.id == id && view.entry == entry,
                changed,
                view.id.clone(),
                view.draft
                    .as_ref()
                    .map_or_default(|d| d.item().title.clone()),
            )
        };
        if same {
            return;
        }
        // A loop only in this service has no library item: the editor
        // knows it by its entry.
        let service_only = id.is_none() && entry.is_some();
        let id = id.or_else(|| entry.clone().filter(|_| service_only));
        let same = {
            let view = self.editor.borrow();
            view.id == id && view.entry == entry
        };
        if same {
            return;
        }
        let in_dialog = self.editor.borrow().in_dialog();
        if changed
            && !in_dialog
            && let Some(previous) = previous
        {
            // Keep the changes until the person says what to do with them.
            let mut view = self.editor.borrow_mut();
            view.banner = Banner::Discard { title, previous };
            view.id = id;
            drop(view);
            self.show_editor(Shown::Status);
            return;
        }
        let opening = id.is_some();
        {
            let mut view = self.editor.borrow_mut();
            view.id = id;
            view.entry = entry;
            view.draft = None;
            view.banner = Banner::None;
            view.variation = 0;
            view.translation = 0;
            view.translations.reset();
            view.cursor = [(0, 0); 3];
            view.close_after_save = false;
            view.typed_order = None;
            view.pending_names = None;
            view.looping = super::loop_editor::LoopView::default();
            view.looping.service_only = service_only;
        }
        self.close_history(Place::Editor);
        let model = self.editor_model();
        model.set_guard_open(false);
        if opening {
            // A new item starts on its first page. The editor window or
            // the details dialog shows once it has loaded.
            model.set_tab(-1);
        } else {
            self.hide_editor_window();
            self.hide_item_details();
        }
        if self.editor.borrow().styles.is_empty() {
            self.load_styles().await;
        }
        if opening {
            self.load_known_names().await;
        }
        self.editor_load().await;
    }

    /// Reads the open item from the library, replacing the draft.
    pub(super) async fn editor_load(&self) {
        let Some(id) = self.editor.borrow().id.clone() else {
            self.editor.borrow_mut().draft = None;
            self.show_editor(Shown::Everything);
            return;
        };
        let entry = self.editor.borrow().entry.clone();
        let details = match entry {
            // The entry's words for this service.
            Some(entry) => self.core.ask(opal_api::GetEntryItem { entry }).await,
            None => self.core.ask(GetItem { id: id.clone() }).await,
        };
        self.editor_theme(id).await;
        self.editor_fields().await;
        let manifest = self.manifest().await;
        match details {
            Ok(details) => {
                self.editor_show_item(details, manifest);
                // The theme list holds the themes for this kind of item,
                // and shows the one it has: both need the item.
                self.load_editor_themes().await;
            }
            Err(error) => {
                self.editor.borrow_mut().draft = None;
                self.show_editor(Shown::Everything);
                self.show_editor_or_dialog();
                self.show_error(&error);
            }
        }
    }

    /// Works out what date fields show while editing: the open service's
    /// date and time, else the next service day (as Preview and Live show
    /// them).
    async fn editor_fields(&self) {
        let Ok(settings) = self.core.ask(opal_api::GetSettings {}).await else {
            return;
        };
        let core = self.service.borrow().service.as_ref().map(|service| {
            opal_model::service::ServiceCore {
                date: service.date.clone(),
                time: service.time.clone(),
                ..Default::default()
            }
        });
        let fields = opal_core::service_name::fields_for(core.as_ref(), &settings.defaults);
        self.show_date_choices(&fields);
        let mut view = self.editor.borrow_mut();
        view.theme_editor.previewer.fields.clone_from(&fields);
        view.fields = fields;
    }

    /// Insert › Date's choices: the service's date in each format, the
    /// default first (typed as a field with no format of its own), then
    /// its time.
    fn show_date_choices(&self, fields: &opal_model::text::FieldValues) {
        use crate::editing::lines::field_char;
        use opal_model::text::{DATE_FIELD, DATE_FORMATS};
        let model = self.editor_model();
        let code = |format: Option<&str>| {
            SharedString::from(field_char(DATE_FIELD, format).map_or_default(String::from))
        };
        let dates = &DATE_FORMATS[..DATE_FORMATS.len() - 1];
        let choices: Vec<SharedString> = dates
            .iter()
            .map(|f| fields.text(DATE_FIELD, Some(f)).into())
            .collect();
        let codes: Vec<SharedString> = dates
            .iter()
            .enumerate()
            .map(|(i, f)| code((i > 0).then_some(*f)))
            .collect();
        model.set_date_choices(slint::ModelRc::new(slint::VecModel::from(choices)));
        model.set_date_codes(slint::ModelRc::new(slint::VecModel::from(codes)));
        let time = DATE_FORMATS[DATE_FORMATS.len() - 1];
        model.set_date_time(fields.text(DATE_FIELD, Some(time)).into());
        model.set_date_time_code(code(Some(time)));
    }

    /// Asks which theme item `id` is shown with, for the slide pictures.
    async fn editor_theme(&self, id: String) {
        // A theme chosen here and not saved yet shows at once.
        let (unsaved, theme) = {
            let view = self.editor.borrow();
            let draft = view.draft.as_ref().filter(|d| d.has_changes());
            (
                draft.is_some(),
                draft
                    .and_then(|d| d.item().theme.as_ref()?.theme)
                    .map(|id| id.to_string()),
            )
        };
        let answer = self
            .core
            .ask(GetItemTheme { id, unsaved, theme })
            .await
            .ok();
        let theme = answer.and_then(|theme| {
            let source = opal_model::theme::ThemeSource::from_name(&theme.source)?;
            let bytes = serde_json::to_vec(&theme.item?).ok()?;
            Some((Item::from_slice(&bytes).ok()?.item, source))
        });
        self.editor.borrow_mut().theme = theme;
    }

    /// Shows the open item with the theme the rule picks now (the theme
    /// level or the library's themes changed), keeping the draft.
    pub(super) async fn editor_retheme(&self) {
        let Some(id) = self.editor.borrow().id.clone() else {
            return;
        };
        self.editor_theme(id).await;
        self.editor.borrow_mut().picture_of = None;
        self.show_current_section();
    }

    fn editor_show_item(&self, details: ItemDetails, manifest: LibraryManifest) {
        let read_only = details.info.read_only;
        match Draft::load(&details.item, read_only, manifest) {
            Ok(mut draft) => {
                let mut view = self.editor.borrow_mut();
                draft.set_chord_view(super::chords::chord_view(view.chords));
                let kind = draft.item().kind();
                // A loop only in the service has no library copy to
                // speak of.
                view.banner = if view.entry.is_some() && !view.looping.service_only {
                    Banner::Info(self.text.text("editor-service-only"))
                } else if draft.is_read_only() {
                    Banner::Info(self.text.text("editor-read-only"))
                } else {
                    Banner::None
                };
                // Saving the item loads it again: its steps to undo stay.
                let same = view
                    .draft
                    .as_ref()
                    .is_some_and(|open| open.item().id == draft.item().id);
                if !same {
                    view.history.clear();
                }
                view.draft = Some(draft);
                view.theme_editor.history.clear();
                view.theme_editor.live = None;
                view.theme_editor.problem.clear();
                // A service entry's own words are checked here; the
                // library's findings are about its copy.
                view.details.folder.clone_from(&details.info.folder);
                view.loaded_issues = view.entry.is_none().then_some(details.issues);
                view.typed_order = None;
                let tab = self.editor_model().get_tab();
                let tabs = tabs_for(kind.as_str());
                let wanted = view.wanted_tab.take();
                if wanted == Some(HISTORY_TAB) && view.has_history() {
                    self.editor_model().set_tab(HISTORY_TAB);
                } else if tab == HISTORY_TAB && view.has_history() {
                    // Saving keeps the History page showing.
                } else if !tabs.contains(&tab) || kind == opal_model::Kind::Theme {
                    // Themes open on the theme editor.
                    self.editor_model().set_tab(tabs[0]);
                }
            }
            Err(error) => {
                self.editor.borrow_mut().draft = None;
                let args = error.fluent_args();
                let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
                self.show_message(&self.text.text_with(error.fluent_id(), &args), true);
            }
        }
        self.show_editor(Shown::Everything);
        self.show_editor_or_dialog();
        if self.editor_model().get_tab() == HISTORY_TAB {
            self.show_history_page();
        }
    }

    /// Shows the open item where it is changed: a picture, a presentation
    /// and other items without an editor in the small details dialog,
    /// anything else in the editor window.
    fn show_editor_or_dialog(&self) {
        let (in_dialog, shown) = {
            let view = self.editor.borrow();
            (view.in_dialog(), view.window_shown)
        };
        if in_dialog {
            self.hide_editor_window();
            self.show_item_details(Shown::Everything);
        } else {
            self.hide_item_details();
            if !shown {
                // The editor always opens on Home, whatever tab was open
                // last time.
                self.editor_model().set_ribbon_tab("home".into());
                self.editor_check_clipboard();
                self.show_editor_window();
            }
        }
    }

    /// The library's manifest, for checking custom fields.
    async fn manifest(&self) -> LibraryManifest {
        let info = self.library.borrow().info();
        let info = match info {
            Some(info) => Some(info),
            None => self
                .core
                .ask(GetLibraryState {})
                .await
                .ok()
                .and_then(|state| state.library),
        };
        let value = info.map_or_else(
            || json!({"format": "opal-library", "version": 1, "id": "00000000-0000-7000-8000-000000000000", "name": ""}),
            |info| json!({"format": "opal-library", "version": 1, "id": info.id, "name": info.name, "fields": info.fields}),
        );
        serde_json::from_value(value.clone())
            .or_else(|_| {
                // Fields this version cannot read are left out.
                let mut value = value;
                value["fields"] = json!([]);
                serde_json::from_value(value)
            })
            .expect("a manifest with no fields is valid")
    }

    /// Reads the library's styles, for the style list and previews.
    async fn load_styles(&self) {
        let search = Search {
            query: String::new(),
            kinds: vec!["style".into()],
            types: Vec::new(),
            fields: Vec::new(),
            favourites: false,
            tags: Vec::new(),
            folder: None,
            subfolders: false,
            sort: opal_api::SearchSort::Title,
            sort_field: None,
            descending: false,
            limit: Some(1000),
            offset: 0,
        };
        let mut styles = BTreeMap::new();
        if let Ok(results) = self.core.ask(search).await {
            for hit in results.hits {
                let Ok(details) = self.core.ask(GetItem { id: hit.item.id }).await else {
                    continue;
                };
                let bytes = serde_json::to_vec(&details.item).unwrap_or_default();
                if let Ok(loaded) = Item::from_slice(&bytes)
                    && let Some(style) = StyleDefinition::from_item(&loaded.item)
                {
                    styles.insert(style.id, style);
                }
            }
        }
        self.editor.borrow_mut().styles = styles;
        self.words_styles_changed();
        self.show_style_list();
        if self.editor.borrow().draft.is_some() {
            self.show_editor(Shown::Words);
        }
    }

    // Actions ------------------------------------------------------------------

    pub(super) fn editor_save(&self) {
        let item = {
            let mut view = self.editor.borrow_mut();
            match &view.draft {
                Some(draft) if draft.can_save() && view.typed_order.is_none() => draft.to_value(),
                // Nothing to save: Save just closes.
                Some(draft) if !draft.has_changes() && view.close_after_save => {
                    view.close_after_save = false;
                    drop(view);
                    let operator = self.rc();
                    spawn(async move { operator.editor_finish().await });
                    return;
                }
                _ => {
                    view.close_after_save = false;
                    return;
                }
            }
        };
        let operator = self.rc();
        let core = self.core.clone();
        let entry = self.editor.borrow().entry.clone();
        spawn(async move {
            let saved = match entry {
                // For this service only: the library's item stays.
                Some(entry) => core.dispatch(opal_api::EditHere { entry, item }).await,
                None => core.dispatch(SaveItem { item }).await,
            };
            match saved {
                Ok(receipt) => {
                    let close = {
                        let mut view = operator.editor.borrow_mut();
                        view.saved_revision = receipt.revision;
                        if matches!(view.banner, Banner::ChangedOutside | Banner::Deleted) {
                            view.banner = Banner::None;
                        }
                        std::mem::take(&mut view.close_after_save)
                    };
                    if close {
                        operator.editor_finish().await;
                    } else {
                        operator.editor_load().await;
                    }
                }
                Err(error) => {
                    operator.editor.borrow_mut().close_after_save = false;
                    operator.quit_after_editor.set(false);
                    if matches!(error, ApiError::ItemReadOnly { .. }) {
                        let mut view = operator.editor.borrow_mut();
                        if let Some(draft) = &mut view.draft {
                            draft.set_read_only();
                        }
                        view.banner = Banner::Info(operator.text.text("editor-read-only"));
                        drop(view);
                        operator.show_editor(Shown::Everything);
                    }
                    operator.show_error(&error);
                }
            }
        });
    }

    fn editor_reload(&self) {
        let operator = self.rc();
        spawn(async move {
            operator.editor.borrow_mut().banner = Banner::None;
            operator.editor_load().await;
        });
    }

    /// Cancel, or the window's close button: closes the window, asking
    /// first when there are changes.
    pub(super) fn editor_cancel(&self) {
        let (changed, title) = {
            let view = self.editor.borrow();
            let changed = !view.in_dialog()
                && view
                    .draft
                    .as_ref()
                    .is_some_and(|d| d.has_changes() && !d.is_read_only());
            let title = view
                .draft
                .as_ref()
                .map_or_default(|d| d.item().title.trim().to_owned());
            (changed, title)
        };
        if !changed {
            let operator = self.rc();
            spawn(async move { operator.editor_finish().await });
            return;
        }
        let title = if title.is_empty() {
            self.text.text("editor-window-untitled")
        } else {
            title
        };
        let model = self.editor_model();
        model.set_guard_text(
            self.text
                .text_with("editor-guard-text", &[("title", &title)])
                .into(),
        );
        model.set_guard_open(true);
        self.show_editor_window();
    }

    /// Changes the title and closes, for checking the question asked
    /// before closing by screenshot.
    pub(super) fn dev_editor_guard(&self) {
        self.edit(Shown::Status, |draft| {
            let title = format!("{} (draft)", draft.item().title);
            draft.set_title(&title);
        });
        self.editor_cancel();
    }

    /// The answer to the question asked before closing: 0 save (then
    /// close), 1 discard, 2 keep editing.
    fn editor_guard(&self, choice: i32) {
        self.editor_model().set_guard_open(false);
        match choice {
            0 => {
                self.editor.borrow_mut().close_after_save = true;
                self.editor_save();
            }
            1 => {
                let operator = self.rc();
                spawn(async move { operator.editor_finish().await });
            }
            _ => self.quit_after_editor.set(false),
        }
    }

    /// Closes the item and the window, dropping the draft, then quits if
    /// that was waiting on the editor.
    pub(super) async fn editor_finish(&self) {
        {
            let mut view = self.editor.borrow_mut();
            view.id = None;
            view.draft = None;
            view.banner = Banner::None;
            view.close_after_save = false;
        }
        self.editor_model().set_guard_open(false);
        self.hide_editor_window();
        self.hide_item_details();
        if let Err(error) = self.core.dispatch(CloseEditor {}).await {
            self.show_error(&error);
        }
        self.show_editor(Shown::Everything);
        if self.quit_after_editor.take() {
            self.service_lets_quit();
        }
    }

    /// Whether Opal can quit now. With unsaved changes in the editor, it
    /// brings the editor forward and asks first; Opal quits once that is
    /// answered with Save or Discard.
    pub(super) fn editor_lets_quit(&self) -> bool {
        let changed = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .is_some_and(|d| d.has_changes() && !d.is_read_only());
        if changed {
            // Opal quits once the changes are saved or discarded.
            self.quit_after_editor.set(true);
            if self.editor.borrow().in_dialog() {
                self.show_item_details(Shown::Status);
            } else {
                self.editor_cancel();
            }
            return false;
        }
        self.hide_editor_window();
        true
    }

    /// Shows the editor window, or brings it to the front, in the operator
    /// window's light or dark scheme.
    pub(super) fn show_editor_window(&self) {
        let scheme = self
            .window
            .global::<crate::Palette<'_>>()
            .get_color_scheme();
        self.editor_window
            .global::<crate::Palette<'_>>()
            .set_color_scheme(scheme);
        let shown = std::mem::replace(&mut self.editor.borrow_mut().window_shown, true);
        if !shown {
            // Showing it configures its surface (and makes it, the first
            // time).
            crate::wgpu_bridge::before_surface_change();
        }
        if !shown && let Err(error) = self.editor_window.show() {
            eprintln!("[opal-ui] the editor window can't be shown: {error}");
            self.editor.borrow_mut().window_shown = false;
            return;
        }
        if !shown {
            super::colour_taskbar_icon(&self.editor_window);
        }
        crate::wgpu_bridge::raise(self.editor_window.window());
        self.sync_window_menu();
    }

    fn hide_editor_window(&self) {
        if std::mem::take(&mut self.editor.borrow_mut().window_shown) {
            crate::wgpu_bridge::before_surface_change();
            let _ = self.editor_window.hide();
        }
        self.stop_editor_video();
        self.sync_window_menu();
    }

    /// The window's title: the item's, and the app's name.
    pub(super) fn show_editor_title(&self) {
        let title = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .map_or_default(|d| d.item().title.trim().to_owned());
        let title = if title.is_empty() {
            self.text.text("editor-window-untitled")
        } else {
            title
        };
        self.editor_model().set_window_title(
            self.text
                .text_with(
                    "editor-window-title",
                    &[("title", &title), ("app", &self.text.text("app-name"))],
                )
                .into(),
        );
        self.sync_window_menu();
    }

    fn editor_banner(&self, button: i32) {
        let banner = self.editor.borrow().banner.clone();
        match (banner, button) {
            (Banner::ChangedOutside, 0) => self.editor_reload(),
            (Banner::ChangedOutside, _) => {
                self.editor.borrow_mut().banner = Banner::None;
                self.show_editor(Shown::Status);
            }
            (Banner::Deleted, _) => {
                let operator = self.rc();
                spawn(async move { operator.editor_finish().await });
            }
            (Banner::Discard { previous, .. }, 0) => {
                // Discard: show what the core has open now.
                let operator = self.rc();
                let core = self.core.clone();
                {
                    let mut view = self.editor.borrow_mut();
                    view.draft = None;
                    view.banner = Banner::None;
                    view.id = Some(previous);
                }
                spawn(async move {
                    match core.ask(GetEditorState {}).await {
                        Ok(state) if state.id.is_some() => {
                            operator.editor_opened(state.id, state.entry).await;
                        }
                        // Closing: tell the core.
                        _ => {
                            let _ = core.dispatch(CloseEditor {}).await;
                            operator.editor_opened(None, None).await;
                        }
                    }
                });
            }
            (Banner::Discard { previous, .. }, _) => {
                // Keep editing: go back to the item with changes.
                {
                    let mut view = self.editor.borrow_mut();
                    view.banner = Banner::None;
                    view.id = Some(previous.clone());
                }
                self.show_editor(Shown::Status);
                let entry = self.editor.borrow().entry.clone();
                self.dispatch(
                    OpenEditor {
                        id: previous,
                        entry,
                    }
                    .into(),
                );
            }
            (Banner::None | Banner::Info(_), _) => {}
        }
    }

    pub(super) fn editor_tab(&self, index: i32) {
        let model = self.editor_model();
        model.set_tab(index);
        // Sheets are shown afresh, tidied, when their tab is chosen.
        match index {
            1 => self.show_words(),
            2 => self.show_arrangements(),
            3 => self.show_translations(),
            HISTORY_TAB => self.show_history_page(),
            _ => {}
        }
        if index != HISTORY_TAB {
            self.close_history(Place::Editor);
        }
    }

    /// Shows the open item's History page, following it.
    fn show_history_page(&self) {
        let id = {
            let view = self.editor.borrow();
            view.has_history().then(|| view.id.clone()).flatten()
        };
        if let Some(id) = id {
            self.show_history(Place::Editor, id);
        }
    }

    /// Opens item `id` in the editor on its History page (History… in the
    /// library's menu), or turns to that page when it is open already.
    pub(super) fn open_history_page(&self, id: String) {
        let open = {
            let view = self.editor.borrow();
            view.id.as_ref() == Some(&id) && view.entry.is_none() && view.draft.is_some()
        };
        if open {
            self.editor_tab(HISTORY_TAB);
            self.show_editor_window();
        } else {
            self.editor.borrow_mut().wanted_tab = Some(HISTORY_TAB);
            self.dispatch(OpenEditor { id, entry: None }.into());
        }
    }

    fn editor_issue(&self, index: i32) {
        let tab = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            let pointer = match &view.loaded_issues {
                Some(issues) => issues.get(to_index(index)).map(|i| i.path.clone()),
                None => draft.issues().get(to_index(index)).map(|i| i.path.clone()),
            };
            pointer.map(|pointer| places::place(&self.text, draft.item(), &pointer).tab)
        };
        if let Some(tab) = tab {
            self.editor_tab(tab.index());
        }
    }

    /// A countdown's kind was chosen: 0 down to a time, 1 for a length of
    /// time, 2 the time of day.
    pub(super) fn countdown_mode_chosen(&self, mode: i32) {
        self.edit(Shown::Details, |draft| {
            draft.change_countdown(|c| match mode {
                0 => {
                    c.seconds = None;
                    c.until.get_or_insert_with(|| "10:00".to_owned());
                }
                1 => {
                    c.until = None;
                    c.seconds.get_or_insert(300.0);
                }
                _ => {
                    c.until = None;
                    c.seconds = None;
                }
            });
        });
    }

    /// A countdown's field changed.
    fn countdown_text(&self, field: &str, value: &str) {
        let optional = |value: &str| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_owned())
        };
        match field {
            "countdown-until" => {
                let until = value.trim().to_owned();
                self.edit(Shown::Status, |d| {
                    d.change_countdown(|c| c.until = Some(until));
                });
            }
            "countdown-length" => {
                let seconds = super::service::parse_length(value)
                    .filter(|s| *s > 0.0 && *s <= opal_model::countdown::MAX_SECONDS);
                if let Some(seconds) = seconds {
                    self.edit(Shown::Details, |d| {
                        d.change_countdown(|c| c.seconds = Some(seconds));
                    });
                }
            }
            "countdown-heading" => {
                let heading = optional(value);
                self.edit(Shown::Status, |d| {
                    d.change_countdown(|c| c.heading = heading);
                });
            }
            "countdown-finished" => {
                let finished = optional(value);
                self.edit(Shown::Status, |d| {
                    d.change_countdown(|c| c.finished = finished);
                });
            }
            _ => {}
        }
    }

    pub(super) fn editor_text(&self, field: &str, value: &str) {
        if field.starts_with("countdown-") {
            self.countdown_text(field, value);
            return;
        }
        let optional = |value: &str| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_owned())
        };
        match field {
            "notes" => {
                // Kept as typed (a trailing line break may be on its way).
                let notes = (!value.trim().is_empty()).then(|| value.to_owned());
                self.edit_run("notes", Shown::Status, |d| d.set_notes(notes));
            }
            "copyright" => {
                let text = optional(value);
                self.edit_run("copyright", Shown::Status, |d| {
                    d.change_song(|c| c.copyright = text);
                });
            }
            "ccli" => {
                let text = optional(value);
                self.edit_run("ccli", Shown::Status, |d| d.change_song(|c| c.ccli = text));
            }
            "tempo" => {
                // The field only takes numbers; empty leaves the tempo out.
                let tempo = optional(value).and_then(|text| text.parse::<f64>().ok());
                self.edit_run("tempo", Shown::Status, |d| {
                    d.change_song(|c| c.tempo = tempo);
                });
            }
            "language" => self.edit_run("language", Shown::Status, |d| d.set_language(value)),
            "colour" => {
                let colour = optional(value);
                self.edit(Shown::Status, |d| d.change_style(|m| m.color = colour));
                self.show_style();
            }
            "highlight" => {
                let colour = optional(value);
                self.edit(Shown::Status, |d| d.change_style(|m| m.highlight = colour));
                self.show_style();
            }
            "size" => {
                let size = optional(value).map(|v| v.parse::<f64>());
                if let Some(Err(_)) = size {
                    return;
                }
                let size = size.and_then(Result::ok);
                self.edit(Shown::Status, |d| d.change_style(|m| m.size = size));
                self.show_style();
            }
            "font" => {
                let font = optional(value);
                self.edit(Shown::Status, |d| d.change_style(|m| m.font = font));
                self.show_style();
            }
            "weight" | "letter-spacing" | "line-height" | "caps" => {
                self.style_text(field, value);
            }
            // Everything the style sets, back to not set, as one change.
            "clear" => {
                self.edit(Shown::Status, |d| {
                    d.change_style(|m| {
                        m.font = None;
                        m.size = None;
                        m.color = None;
                        m.highlight = None;
                        m.caps = None;
                        m.weight = None;
                        m.letter_spacing = None;
                        m.line_height = None;
                        for property in FLAGS {
                            lines::set_flag(m, property, None);
                        }
                    });
                });
                self.show_style();
            }
            _ => {}
        }
    }

    /// A style's weight, letter or line spacing, or capitals, as typed or
    /// chosen; empty leaves it to the theme.
    fn style_text(&self, field: &str, value: &str) {
        match field {
            // One of the font's own weights, 1 to 1000.
            "weight" => {
                let Ok(weight) = style_number(value, |w| (1.0..=1000.0).contains(&w)) else {
                    return;
                };
                self.edit(Shown::Status, |d| d.change_style(|m| m.weight = weight));
            }
            // Typed in percent of the size; kept in ems.
            "letter-spacing" => {
                let Ok(spacing) = style_number(value, |v| (-50.0..=200.0).contains(&v)) else {
                    return;
                };
                let spacing = spacing.map(|v| crate::editing::theme::round(v / 100.0, 4));
                self.edit(Shown::Status, |d| {
                    d.change_style(|m| m.letter_spacing = spacing);
                });
            }
            "line-height" => {
                let Ok(height) = style_number(value, |v| v > 0.0 && v <= 5.0) else {
                    return;
                };
                let height = height.map(|v| crate::editing::theme::round(v, 3));
                self.edit(Shown::Status, |d| {
                    d.change_style(|m| m.line_height = height);
                });
            }
            // "none" (as typed), "all" or "small"; empty for not set.
            "caps" => {
                let value = value.trim();
                let caps = (!value.is_empty()).then(|| Caps::from(value));
                self.edit(Shown::Status, |d| d.change_style(|m| m.caps = caps));
            }
            _ => return,
        }
        self.show_style();
    }

    fn editor_format(&self, place: i32, change: &str) {
        // The words stay the same, so the slide beside them wouldn't know
        // to draw itself again: forget what it shows.
        self.editor.borrow_mut().picture_of = None;
        let model = self.editor_model();
        let change = match change {
            "bold" => FormatChange::Toggle(MarkProperty::Bold),
            "italic" => FormatChange::Toggle(MarkProperty::Italic),
            "underline" => FormatChange::Toggle(MarkProperty::Underline),
            "strikethrough" => FormatChange::Toggle(MarkProperty::Strikethrough),
            "superscript" => FormatChange::Toggle(MarkProperty::Superscript),
            "subscript" => FormatChange::Toggle(MarkProperty::Subscript),
            "all-caps" => FormatChange::Caps(opal_model::text::Caps::All),
            "small-caps" => FormatChange::Caps(opal_model::text::Caps::Small),
            "clear" => FormatChange::Clear,
            "grow" | "shrink" => {
                self.ribbon_grow(place, change == "grow");
                return;
            }
            "style" => {
                let index = model.get_style_index();
                // The list goes back to its title so the same style can be
                // chosen again.
                model.set_style_index(0);
                match self.style_change(index) {
                    Some(change) => change,
                    None => return,
                }
            }
            _ => return,
        };
        self.apply_format(place, &change);
    }

    /// The change that gives the words style `index` of the style list: 1
    /// for no style, then each style (0 is the list's title).
    fn style_change(&self, index: i32) -> Option<FormatChange> {
        match index {
            ..=0 => None,
            1 => Some(FormatChange::Style(None)),
            n => usize::try_from(n - 2)
                .ok()
                .and_then(|i| self.editor.borrow().styles.keys().nth(i).copied())
                .map(|style| FormatChange::Style(Some(style))),
        }
    }

    /// Turns Paste on only while the clipboard holds text. A clipboard
    /// that can't be read leaves Paste on, so it is never wrongly off.
    fn editor_check_clipboard(&self) {
        let has_text = arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.get_text())
            .map_or_else(
                |error| !matches!(error, arboard::Error::ContentNotAvailable),
                |text| !text.is_empty(),
            );
        self.editor_model().set_clipboard_has_text(has_text);
    }

    /// The pointer (or the keyboard) rested on style `index` of the
    /// gallery: it shows on the selected words and the slide beside them,
    /// changing nothing until it is chosen. -1 puts back what was there.
    /// Without a selection there is nothing to preview.
    fn editor_style_peek(&self, index: i32) {
        let put_back = {
            let mut view = self.editor.borrow_mut();
            let view = &mut *view;
            match (view.style_peek.take(), view.draft.as_mut()) {
                (Some(before), Some(draft)) => {
                    draft.replace(before);
                    view.forget_picture();
                    true
                }
                _ => false,
            }
        };
        let change = (index >= 0).then(|| self.style_change(index + 1)).flatten();
        let (anchor, cursor) = self.editor.borrow().cursor[0];
        let previewed = match change {
            Some(change)
                if anchor != cursor
                    && self
                        .editor
                        .borrow()
                        .draft
                        .as_ref()
                        .is_some_and(|d| !d.is_read_only()) =>
            {
                let Some(of) = self.sheet_of(0) else {
                    return;
                };
                let text = self.sheet_text(0);
                let mut view = self.editor.borrow_mut();
                let view = &mut *view;
                let names = view.names.clone();
                if let Some(draft) = view.draft.as_mut() {
                    view.style_peek = Some(draft.item().clone());
                    draft.format_sheet(&of, &text, anchor, cursor, &change, &names);
                    view.forget_picture();
                }
                true
            }
            _ => false,
        };
        if put_back || previewed {
            self.show_editor(Shown::Status);
        }
    }

    /// Changes the formatting of the selection in sheet `place`.
    fn apply_format(&self, place: i32, change: &FormatChange) {
        let Some(of) = self.sheet_of(place) else {
            return;
        };
        let (anchor, cursor) = self.editor.borrow().cursor[to_index(place).min(2)];
        let text = self.sheet_text(place);
        let names = self.editor.borrow().names.clone();
        self.edit(Shown::Status, |draft| {
            draft.format_sheet(&of, &text, anchor, cursor, change, &names);
        });
        self.show_current_section();
    }

    fn editor_languages(&self, first: i32, second: i32) {
        let (variation, original, tags) = {
            let view = self.editor.borrow();
            let Some(lyrics) = view.draft.as_ref().and_then(|d| d.item().body.lyrics()) else {
                return;
            };
            (
                view.variation,
                lyrics.language.clone(),
                lyrics.translations.keys().cloned().collect::<Vec<_>>(),
            )
        };
        let first_tag = match first {
            0 => original.clone(),
            n => usize::try_from(n - 1)
                .ok()
                .and_then(|i| tags.get(i).cloned()),
        };
        let mut seconds: Vec<LanguageTag> = original.iter().cloned().collect();
        seconds.extend(tags.iter().cloned());
        let second_tag = usize::try_from(second - 1)
            .ok()
            .and_then(|i| seconds.get(i).cloned());
        let languages = match (first, second_tag) {
            (0, None) => Vec::new(),
            (_, None) => first_tag.into_iter().collect(),
            (_, Some(second)) => first_tag.into_iter().chain(Some(second)).collect(),
        };
        self.edit(Shown::Arrangements, |d| {
            d.set_variation_languages(variation, languages);
        });
    }

    /// An order was typed: the default arrangement's (`arrangement` -1)
    /// or that arrangement's. While a tag names no section the draft keeps
    /// its order, the text stays as typed, and the item can't be saved.
    fn editor_verse_order(&self, arrangement: i32, typed: &str) {
        let index = usize::try_from(arrangement).unwrap_or(0);
        let name = self.text.text("editor-default-arrangement-name");
        let unknown = {
            let view = self.editor.borrow();
            view.draft
                .as_ref()
                .is_some_and(|d| !d.typed_order_problems(typed).unknown.is_empty())
        };
        self.editor.borrow_mut().typed_order = unknown.then(|| (index, typed.to_owned()));
        self.edit(Shown::Status, |draft| {
            draft.set_typed_order(index, typed, &name);
        });
        self.show_order_messages();
        // The arrangements page shows the order too, under its sections.
        if arrangement >= 0 || self.editor_model().get_tab() == 2 {
            self.show_arrangements();
        }
    }

    /// Adds section `index` (its place in the section list) to the end of
    /// an order: the default arrangement's (`arrangement` -1) or that one's.
    fn editor_order_tag(&self, arrangement: i32, index: i32) {
        let variation = usize::try_from(arrangement).unwrap_or(0);
        let tag = {
            let view = self.editor.borrow();
            view.draft.as_ref().and_then(|d| {
                d.typed_order_problems("")
                    .valid
                    .get(to_index(index))
                    .cloned()
            })
        };
        let Some(tag) = tag else { return };
        let typed = {
            let view = self.editor.borrow();
            match &view.typed_order {
                Some((at, text)) if *at == variation => text.clone(),
                _ => view
                    .draft
                    .as_ref()
                    .map_or_default(|d| d.typed_order(variation)),
            }
        };
        let typed = if typed.trim().is_empty() {
            tag
        } else {
            format!("{} {tag}", typed.trim_end())
        };
        self.editor_verse_order(arrangement, &typed);
        if arrangement < 0 {
            self.editor_model().set_verse_order(typed.into());
        }
    }

    /// An order as typed so far: what is in its field, or else as saved.
    fn typed_order_text(&self, variation: usize) -> String {
        let view = self.editor.borrow();
        match &view.typed_order {
            Some((at, text)) if *at == variation => text.clone(),
            _ => view
                .draft
                .as_ref()
                .map_or_default(|d| d.typed_order(variation)),
        }
    }

    /// Changes an order's tags (the default arrangement's for
    /// `arrangement` -1) with `change`, as if they were typed so.
    fn editor_order_pills(&self, arrangement: i32, change: impl FnOnce(&mut Vec<String>)) {
        let variation = usize::try_from(arrangement).unwrap_or(0);
        let mut tags: Vec<String> = self
            .typed_order_text(variation)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        change(&mut tags);
        let typed = tags.join(" ");
        self.editor_verse_order(arrangement, &typed);
        if arrangement < 0 {
            self.editor_model().set_verse_order(typed.into());
        }
    }

    /// An order's tags as pills, each in its section's colour or an error
    /// with what is wrong, and the order as a screen reader says it.
    pub(super) fn order_pills(&self, variation: usize) -> (Vec<crate::OrderPill>, String) {
        let typed = self.typed_order_text(variation);
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else {
            return (Vec::new(), String::new());
        };
        let Some(lyrics) = draft.item().body.lyrics() else {
            return (Vec::new(), String::new());
        };
        let valid = draft.typed_order_problems("").valid.join(", ");
        let pills: Vec<crate::OrderPill> = typed
            .split_whitespace()
            .map(|tag| {
                let found = opal_model::parse_order(&lyrics.sections, tag)
                    .order
                    .first()
                    .and_then(|id| lyrics.sections.iter().find(|s| &s.id == id));
                match found {
                    Some(section) => crate::OrderPill {
                        text: tag.into(),
                        colour: colour_of(section.section_type.as_str()),
                        step: section_step(section.id.as_str()),
                        error: false,
                        tip: SharedString::new(),
                    },
                    None => crate::OrderPill {
                        text: tag.into(),
                        colour: -1,
                        step: 0,
                        error: true,
                        tip: self
                            .text
                            .text_with(
                                "editor-verse-order-unknown",
                                &[("count", "1"), ("tags", tag), ("valid", &valid)],
                            )
                            .into(),
                    },
                }
            })
            .collect();
        let spoken = typed.split_whitespace().collect::<Vec<_>>().join(", ");
        (pills, spoken)
    }

    /// The typed orders' messages: what is wrong with each, or that none
    /// is typed.
    fn show_order_messages(&self) {
        let model = self.editor_model();
        let default_message = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            let typed = |index: usize| match &view.typed_order {
                Some((at, text)) if *at == index => text.clone(),
                _ => draft.typed_order(index),
            };
            let message = |index: usize| {
                let problems = draft.typed_order_problems(&typed(index));
                order_message(&self.text, &problems)
            };
            message(0)
        };
        model.set_verse_order_message(default_message.0.into());
        model.set_verse_order_level(default_message.1);
        let (pills, spoken) = self.order_pills(0);
        model.set_verse_order_pills(ModelRc::new(VecModel::from(pills)));
        model.set_verse_order_spoken(spoken.into());
    }

    /// What is wrong with arrangement `variation`'s order, and how badly
    /// (0 nothing, 1 a warning, 2 an error). Only the default arrangement
    /// is warned about sections it leaves out: another may leave out what
    /// it likes.
    pub(super) fn order_message_of(&self, variation: usize) -> (String, i32) {
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else {
            return (String::new(), 0);
        };
        let typed = match &view.typed_order {
            Some((at, text)) if *at == variation => text.clone(),
            _ => draft.typed_order(variation),
        };
        let (message, level) = order_message(&self.text, &draft.typed_order_problems(&typed));
        if variation == 0 || level == 2 {
            (message, level)
        } else {
            (String::new(), 0)
        }
    }

    /// What was typed in list `list`'s box: one name is added (unless the
    /// song has it); several are asked about first.
    fn editor_list_add(&self, list: &str, typed: &str, role: i32, entry: &str) {
        let Some(list) = SongList::from_name(list) else {
            return;
        };
        let names = lists::split_names(typed);
        let role = role_at(role);
        match names.as_slice() {
            [] => {}
            [name] => self.add_names(list, std::slice::from_ref(name), role.as_ref(), entry),
            _ => {
                let known = self.known_names(list);
                let new = |name: &String| {
                    if known.iter().any(|k| lists::same_name(k, name)) {
                        name.clone()
                    } else {
                        self.text
                            .text_with("editor-multiple-new", &[("name", name)])
                    }
                };
                let model = self.editor_model();
                model.set_multiple_heading(
                    self.text
                        .text(&format!("editor-multiple-{}", list.as_str()))
                        .into(),
                );
                model.set_multiple_names(strings(names.iter().map(new).collect()));
                model.set_multiple_open(true);
                self.editor.borrow_mut().pending_names =
                    Some((list, names, role, entry.to_owned()));
            }
        }
    }

    /// The answer about adding several names at once.
    fn editor_multiple(&self, add: bool) {
        self.editor_model().set_multiple_open(false);
        let pending = self.editor.borrow_mut().pending_names.take();
        if let (true, Some((list, names, role, entry))) = (add, pending) {
            self.add_names(list, &names, role.as_ref(), &entry);
        }
    }

    /// Adds names to a list, and says which were already on it.
    fn add_names(&self, list: SongList, names: &[String], role: Option<&AuthorRole>, entry: &str) {
        let mut already = Vec::new();
        self.edit(Shown::Details, |draft| {
            for name in names {
                if !draft.add_to_list(list, name, role.cloned(), entry) {
                    already.push(name.clone());
                }
            }
        });
        let message = already.first().map_or_else(String::new, |name| {
            self.text
                .text_with("editor-list-duplicate", &[("name", name)])
        });
        let model = self.editor_model();
        model.set_list_message_list(list.as_str().into());
        model.set_list_message(message.into());
        model.set_suggestions(ModelRc::default());
    }

    /// The names the library already has for a list, for suggesting.
    fn known_names(&self, list: SongList) -> Vec<String> {
        self.editor
            .borrow()
            .known
            .get(list.as_str())
            .cloned()
            .unwrap_or_default()
    }

    /// A list's box is being typed in: suggests names the library has.
    fn editor_list_typed(&self, list: &str, typed: &str) {
        let Some(list) = SongList::from_name(list) else {
            return;
        };
        let model = self.editor_model();
        model.set_list_message(SharedString::new());
        let taken = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .map_or_default(|d| d.list_names(list));
        // Of several typed at once, the last is the one being typed.
        let current = typed.rsplit([',', ';']).next().unwrap_or_default();
        let matches = lists::suggestions(&self.known_names(list), &taken, current, 6);
        model.set_suggest_list(list.as_str().into());
        model.set_suggestions(strings(matches));
    }

    /// Adds `typed` to the authors, for checking by screenshot.
    pub(super) fn dev_editor_list(&self, typed: &str) {
        self.editor_list_add("authors", typed, 1, "");
    }

    /// Types `typed` in the authors' box and shows its suggestions, for
    /// checking by screenshot.
    pub(super) fn dev_editor_suggest(&self, typed: &str) {
        self.editor_list_typed("authors", typed);
        let model = self.editor_model();
        model.set_suggest_typed(typed.into());
        model.set_suggest_request(model.get_suggest_request().wrapping_add(1));
    }

    /// Reads the names the library's songs use, for suggesting them.
    pub(super) async fn load_known_names(&self) {
        let mut known = BTreeMap::new();
        for (list, field) in [
            (SongList::Authors, opal_api::SharedField::Authors),
            (SongList::Topics, opal_api::SharedField::Topics),
            (SongList::Songbooks, opal_api::SharedField::Songbooks),
        ] {
            if let Ok(values) = self.core.ask(opal_api::ListSharedValues { field }).await {
                known.insert(
                    list.as_str().to_owned(),
                    values.values.into_iter().map(|v| v.value).collect(),
                );
            }
        }
        if let Ok(tags) = self
            .core
            .ask(opal_api::ListTags {
                tab: Some(opal_api::FolderTab::Presentations),
            })
            .await
        {
            known.insert(
                SongList::Tags.as_str().to_owned(),
                tags.tags.into_iter().map(|t| t.tag).collect(),
            );
        }
        self.editor.borrow_mut().known = known;
        self.load_folders().await;
    }

    /// The selection's colour, highlight, size (percent) or font was set,
    /// or emptied to leave it to the style and theme.
    fn editor_format_value(&self, place: i32, property: &str, value: &str) {
        // The words stay the same, so the slide beside them wouldn't know
        // to draw itself again: forget what it shows.
        self.editor.borrow_mut().picture_of = None;
        let value = value.trim();
        let text = (!value.is_empty()).then(|| value.to_owned());
        let mark = match property {
            "colour" | "highlight" => {
                if let Some(colour) = &text
                    && !is_colour(colour)
                {
                    self.show_message(&self.text.text("editor-colour-problem"), true);
                    return;
                }
                if property == "colour" {
                    MarkValue::Colour(text)
                } else {
                    MarkValue::Highlight(text)
                }
            }
            // Typed in points; kept relative to the theme's size, so the
            // words grow and shrink with it.
            "size" => match text.map(|t| t.parse::<f64>()) {
                None => MarkValue::Size(None),
                Some(Ok(points)) if points > 0.0 => {
                    let base = self.editor.borrow().words_points;
                    let base = if base > 0.0 {
                        base
                    } else {
                        DEFAULT_WORDS_POINTS
                    };
                    MarkValue::Size(Some(crate::editing::theme::round(points / base, 4)))
                }
                Some(_) => return,
            },
            "font" => MarkValue::Font(text),
            _ => return,
        };
        self.apply_format(place, &FormatChange::Value(mark));
    }

    /// The theme list's choice: 0 the library's default, then the themes.
    fn editor_theme_chosen(&self, index: i32) {
        let theme = usize::try_from(index - 1)
            .ok()
            .and_then(|i| self.editor.borrow().themes.get(i).map(|(id, _)| *id));
        self.edit(Shown::Status, |draft| draft.set_theme(theme));
        let operator = self.rc();
        spawn(async move { operator.editor_retheme().await });
    }

    /// Reads the library's themes, for the theme list.
    pub(super) async fn load_editor_themes(&self) {
        let search = Search {
            query: String::new(),
            kinds: vec!["theme".into()],
            types: Vec::new(),
            fields: Vec::new(),
            favourites: false,
            tags: Vec::new(),
            folder: None,
            subfolders: false,
            sort: opal_api::SearchSort::Title,
            sort_field: None,
            descending: false,
            limit: Some(1000),
            offset: 0,
        };
        let hits = self
            .core
            .ask(search)
            .await
            .map_or_else(|_| Vec::new(), |results| results.hits);
        // Only the themes for this kind of item, and the one it has.
        let (kind, chosen) = {
            let view = self.editor.borrow();
            let item = view.draft.as_ref().map(Draft::item);
            (
                item.map(|item| item.kind().as_str().to_owned()),
                item.and_then(|item| item.theme.as_ref()?.theme),
            )
        };
        let mut themes = Vec::new();
        let mut titles = Vec::new();
        // The gallery's thumbnails, drawn as the Themes tab's are.
        self.draw_thumbnails(&hits);
        for hit in hits {
            let Ok(id) = opal_model::ItemId::parse(&hit.item.id) else {
                continue;
            };
            titles.push((id, hit.item.title.clone()));
            let fits = kind.as_deref().is_none_or(|kind| {
                super::themes::theme_fits(hit.item.theme_for.as_deref(), kind, false)
            });
            if fits || chosen == Some(id) {
                themes.push((id, hit.item.title));
            }
        }
        {
            let mut view = self.editor.borrow_mut();
            view.themes = themes;
            view.theme_titles = titles;
        }
        self.show_theme_choice();
    }

    /// The theme list and the item's choice in it.
    fn show_theme_choice(&self) {
        let view = self.editor.borrow();
        let default = self.library_themes().0.and_then(|id| {
            view.theme_titles
                .iter()
                .find(|(theme, _)| theme.to_string() == id)
                .map(|(_, title)| title.clone())
        });
        let mut names = vec![match default {
            Some(name) => self
                .text
                .text_with("editor-theme-default", &[("name", &name)]),
            None => self.text.text("editor-theme-default-built-in"),
        }];
        names.extend(view.themes.iter().map(|(_, title)| title.clone()));
        let chosen = view
            .draft
            .as_ref()
            .and_then(|d| d.item().theme.as_ref()?.theme)
            .and_then(|id| view.themes.iter().position(|(theme, _)| *theme == id))
            .map_or(0, |i| to_i32(i + 1));
        let model = self.editor_model();
        model.set_themes(strings(names));
        model.set_theme_index(chosen);
        drop(view);
        self.show_theme_items();
    }

    /// The ⋯ menu's export and import.
    fn editor_menu(&self, action: &str) {
        let (id, kind) = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            (draft.item().id.to_string(), draft.item().kind())
        };
        match action {
            "export-openlyrics" => self.export_openlyrics(id),
            "export-package" => self.export_pack(id),
            "import" => self.editor_import(kind == opal_model::Kind::Theme),
            "import-copied" => self.open_import_song(Some(id)),
            _ => {}
        }
    }

    /// Asks for a file, and replaces the draft with the song (or theme) in
    /// it, keeping the item's id. Nothing is saved until Save.
    fn editor_import(&self, theme: bool) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let title = if theme {
                "editor-import-theme-title"
            } else {
                "editor-import-song-title"
            };
            let extensions: &[&str] = if theme {
                &["opal", "otz", "xml"]
            } else {
                &[
                    "opal", "xml", "cho", "chordpro", "chopro", "txt", "usr", "sbsong", "pro6",
                    "pro5", "pro4",
                ]
            };
            let Some(path) = pickers::open_file(
                &operator.window,
                &text.text(title),
                &text.text("editor-import-files"),
                extensions,
            )
            .await
            else {
                return;
            };
            let file = path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            let read = operator
                .core
                .ask(opal_api::ReadItemFile {
                    path: path.to_string_lossy().into_owned(),
                    item_kind: if theme { "theme" } else { "song" }.to_owned(),
                })
                .await;
            let loaded = read.ok().and_then(|details| {
                let bytes = serde_json::to_vec(&details.item).ok()?;
                Item::from_slice(&bytes).ok().map(|loaded| loaded.item)
            });
            let Some(item) = loaded else {
                operator.show_message(
                    &text.text_with("editor-import-nothing", &[("file", &file)]),
                    true,
                );
                return;
            };
            operator.replace_in_editor(item);
            operator.show_message(
                &text.text_with("editor-imported", &[("file", &file)]),
                false,
            );
        });
    }

    /// Replaces the editor's draft with `item`, keeping the item's id,
    /// when it was made, whether it is a favourite and its notes. Nothing
    /// is saved until Save.
    pub(super) fn replace_in_editor(&self, mut item: Item) {
        self.edit(Shown::Everything, |draft| {
            let current = draft.item();
            item.id = current.id;
            item.created.clone_from(&current.created);
            item.favourite = current.favourite;
            if item.notes.is_none() {
                item.notes.clone_from(&current.notes);
            }
            draft.replace(item);
        });
    }

    // Changing the draft ----------------------------------------------------------

    /// Changes the draft with `f`, then shows `shown` again. The change is
    /// a step for Undo.
    pub(super) fn edit(&self, shown: Shown, f: impl FnOnce(&mut Draft)) {
        self.edit_run("", shown, f);
    }

    /// As [`Self::edit`], for a change made a little at a time, such as
    /// typing: changes with the same `run` close together undo as one.
    pub(super) fn edit_run(&self, run: &str, shown: Shown, f: impl FnOnce(&mut Draft)) {
        {
            let mut view = self.editor.borrow_mut();
            let view = &mut *view;
            let Some(draft) = &mut view.draft else {
                return;
            };
            // A style being previewed never becomes part of a change.
            if let Some(before) = view.style_peek.take() {
                draft.replace(before);
            }
            let before = draft.item().clone();
            f(draft);
            view.record(run.to_owned(), before);
            view.loaded_issues = None;
        }
        self.show_editor(shown);
    }

    /// Undoes (or redoes) the last change to the draft, whatever it was:
    /// typing, formatting, a detail or how slides look. `None` when there
    /// is none.
    pub(super) fn editor_history(&self, redo: bool) -> Option<Undone> {
        let selection = {
            let mut view = self.editor.borrow_mut();
            let view = &mut *view;
            let draft = view.draft.as_mut()?;
            if draft.is_read_only() {
                return None;
            }
            let now = Snapshot {
                item: draft.item().clone(),
                cursor: view.cursor,
            };
            let back = if redo {
                view.history.redo(now)
            } else {
                view.history.undo(now)
            }?;
            draft.replace(back.item);
            view.cursor = back.cursor;
            view.loaded_issues = None;
            view.typed_order = None;
            view.forget_picture();
            back.cursor[0]
        };
        let before = self.sheet_text(0);
        self.show_editor(Shown::Everything);
        let words = self.sheet_text(0);
        // The selection as it was, where the words still reach.
        let within = |at: usize| {
            let mut at = at.min(words.len());
            while !words.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        let selection = (within(selection.0), within(selection.1));
        {
            let mut view = self.editor.borrow_mut();
            view.words_len = words.len();
            view.cursor[0] = selection;
        }
        self.show_current_section();
        Some(Undone {
            selection,
            words_changed: before != words,
        })
    }

    /// Undo or Redo from a button or the menu: the cursor goes to where
    /// the words changed.
    pub(super) fn editor_undo_redo(&self, redo: bool) -> bool {
        let Some(undone) = self.editor_history(redo) else {
            return false;
        };
        if undone.words_changed {
            let model = self.editor_model();
            model.set_jump_offset(to_i32(undone.selection.1));
            model.set_jump_request(model.get_jump_request().wrapping_add(1));
        }
        true
    }

    /// Changes the draft with `f`, which may refuse.
    pub(super) fn editor_try(
        &self,
        f: impl FnOnce(&mut Draft) -> Result<(), NameProblem>,
    ) -> Result<(), NameProblem> {
        let mut result = Ok(());
        self.edit(Shown::Status, |draft| result = f(draft));
        result
    }

    /// Shows a refused name change, and puts the field back.
    pub(super) fn name_result(&self, result: Result<(), NameProblem>, shown: Shown) {
        if let Err(problem) = result {
            self.show_message(&self.text.text(problem.fluent_id()), true);
        }
        self.show_editor(shown);
    }

    pub(super) fn translation_language(&self) -> Option<LanguageTag> {
        let view = self.editor.borrow();
        let lyrics = view.draft.as_ref()?.item().body.lyrics()?;
        lyrics.translations.keys().nth(view.translation).cloned()
    }

    // Showing the draft ---------------------------------------------------------

    pub(super) fn show_editor(&self, shown: Shown) {
        let model = self.editor_model();
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else {
            model.set_open(false);
            let empty = if view.id.is_some() {
                self.text.text("editor-loading")
            } else {
                self.text.text("editor-nothing-open")
            };
            model.set_empty_text(empty.into());
            drop(view);
            return;
        };
        if view.in_dialog() {
            drop(view);
            self.show_item_details(shown);
            return;
        }
        model.set_open(true);
        let kind = draft.item().kind().as_str().to_owned();
        model.set_kind(kind.as_str().into());
        model.set_read_only(draft.is_read_only());
        drop(view);

        if matches!(shown, Shown::Everything) {
            self.show_tabs(&kind);
        }
        self.show_status();
        if matches!(shown, Shown::Everything) {
            let view = self.editor.borrow();
            if let Some(draft) = &view.draft {
                model.set_heading(draft.item().title.as_str().into());
            }
            drop(view);
            self.show_editor_title();
        }
        if matches!(shown, Shown::Details | Shown::Everything) {
            self.show_details();
        }
        if matches!(shown, Shown::Everything) {
            self.show_theme_editor();
        }
        if matches!(shown, Shown::Words | Shown::Everything) {
            self.show_words();
            self.show_style();
        }
        if matches!(
            shown,
            Shown::Arrangements | Shown::Words | Shown::Everything
        ) {
            self.show_arrangements();
        }
        if matches!(
            shown,
            Shown::Translations | Shown::Words | Shown::Everything
        ) {
            self.show_translations();
        }
        if kind == "loop" {
            self.show_loop();
        }
        self.show_chord_controls();
        // The words box's formatting follows the draft.
        let place = self.words.borrow().place;
        self.words_lay_out(place);
    }

    fn show_tabs(&self, kind: &str) {
        let text = &self.text;
        let tabs: Vec<EditorTab> = tabs_for(kind)
            .into_iter()
            .map(|index| EditorTab {
                title: text
                    .text(match (index, kind) {
                        (0, _) => "editor-tab-details",
                        (1, "style") => "editor-tab-style",
                        (1, "loop") => "loop-editor-items",
                        (1, _) => "editor-tab-words",
                        (2, _) => "editor-tab-arrangements",
                        (3, _) => "editor-tab-translations",
                        _ => "editor-tab-theme",
                    })
                    .into(),
                index,
                attention: SharedString::new(),
            })
            .collect();
        self.editor_model()
            .set_tabs(ModelRc::new(VecModel::from(tabs)));
        let model = self.editor_model();
        model.set_history_shown(self.editor.borrow().has_history());
        model.set_history_text(text.text("editor-tab-history").into());
    }

    /// The save state, the banner and the problems.
    #[allow(clippy::too_many_lines, reason = "each part is short")]
    fn show_status(&self) {
        let text = &self.text;
        let model = self.editor_model();
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else { return };
        let (can_undo, can_redo) = view.history.can();
        model.set_can_undo(can_undo && !draft.is_read_only());
        model.set_can_redo(can_redo && !draft.is_read_only());

        // What validation found: as the library said when the item was
        // loaded, then as checked here after each change.
        let issues: Vec<(bool, String, String)> = match &view.loaded_issues {
            Some(issues) => issues
                .iter()
                .map(|issue| {
                    (
                        issue.severity == IssueSeverity::Error,
                        text::problem(text, &issue.problem),
                        places::place(text, draft.item(), &issue.path).text,
                    )
                })
                .collect(),
            None => draft
                .issues()
                .iter()
                .map(|issue| {
                    let args = issue.problem.fluent_args();
                    let args: Vec<(&str, &str)> =
                        args.iter().map(|(k, v)| (*k, v.as_str())).collect();
                    (
                        issue.problem.severity() == Severity::Error,
                        text.text_with(issue.problem.fluent_id(), &args),
                        places::place(text, draft.item(), &issue.path).text,
                    )
                })
                .collect(),
        };
        let errors = issues.iter().filter(|(error, ..)| *error).count();
        let warnings = issues.len() - errors;
        let mut counts = Vec::new();
        if errors > 0 {
            counts.push(text.text_with("library-panel-errors", &[("count", &errors.to_string())]));
        }
        if warnings > 0 {
            counts.push(text.text_with(
                "library-panel-warnings",
                &[("count", &warnings.to_string())],
            ));
        }
        // Nothing to say while nothing is wrong.
        let issues_text = if counts.is_empty() {
            String::new()
        } else {
            format!(
                "{}: {}",
                text.text("editor-issues"),
                counts.join(&text.text("library-panel-note-separator"))
            )
        };
        model.set_issues(ModelRc::new(VecModel::from(
            issues
                .into_iter()
                .map(|(error, message, place)| EditorIssue {
                    error,
                    message: message.into(),
                    place: place.into(),
                })
                .collect::<Vec<_>>(),
        )));
        model.set_issues_text(issues_text.into());

        let changed = draft.has_changes();
        // A typed order naming no section is a problem too.
        let order_wrong = view.typed_order.is_some();
        let blocked = draft.has_errors() || order_wrong;
        let errors = errors + usize::from(order_wrong);
        // A change the theme editor couldn't make.
        let theme_problem = view.theme_editor.problem.clone();
        let status = if draft.is_read_only() {
            text.text("library-panel-read-only")
        } else if !theme_problem.is_empty() {
            theme_problem.clone()
        } else if blocked {
            text.text_with("editor-cant-save", &[("count", &errors.to_string())])
        } else if changed {
            text.text("editor-unsaved")
        } else {
            // Saved, which needs no saying.
            String::new()
        };
        model.set_status(status.into());
        model.set_status_is_error(blocked || !theme_problem.is_empty());
        model.set_has_changes(changed);
        model.set_can_save(draft.can_save() && !order_wrong);

        let (banner, first, second) = match &view.banner {
            Banner::None => (String::new(), String::new(), String::new()),
            Banner::Info(message) => (message.clone(), String::new(), String::new()),
            Banner::ChangedOutside => (
                text.text("editor-changed-outside"),
                text.text("editor-reload"),
                text.text("editor-keep-mine"),
            ),
            Banner::Deleted => (
                text.text("editor-deleted"),
                text.text("editor-close"),
                String::new(),
            ),
            Banner::Discard { title, .. } => (
                text.text_with("editor-discard-question", &[("title", title)]),
                text.text("editor-discard"),
                text.text("editor-keep-editing"),
            ),
        };
        // A loop changed for this service only says so as information.
        model.set_banner_info(
            draft.item().kind() == opal_model::Kind::Loop
                && view.entry.is_some()
                && matches!(view.banner, Banner::Info(_)),
        );
        model.set_banner(banner.into());
        model.set_banner_first(first.into());
        model.set_banner_second(second.into());

        // The Details page's dot: a song without copyright information or
        // an author.
        let attention = match draft.item().body.song_core() {
            Some(core)
                if core
                    .copyright
                    .as_deref()
                    .is_none_or(|c| c.trim().is_empty()) =>
            {
                text.text("editor-copyright-missing")
            }
            Some(core) if core.authors.is_empty() => text.text("editor-author-missing"),
            _ => String::new(),
        };
        let tabs = model.get_tabs();
        for row in 0..tabs.row_count() {
            if let Some(mut tab) = tabs.row_data(row)
                && tab.index == 0
                && tab.attention.as_str() != attention
            {
                tab.attention = attention.as_str().into();
                tabs.set_row_data(row, tab);
            }
        }
    }

    #[allow(clippy::too_many_lines, reason = "one line or so per field")]
    fn show_details(&self) {
        let text = &self.text;
        let model = self.editor_model();
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else { return };
        let item = draft.item();
        model.set_title(item.title.as_str().into());
        model.set_notes(item.notes.clone().unwrap_or_default().into());
        model.set_favourite(item.favourite);
        model.set_theme_use(
            crate::editing::theme::content(item)
                .and_then(|c| {
                    opal_model::theme::ThemeUse::ALL
                        .iter()
                        .position(|u| *u == c.use_for)
                })
                .and_then(|i| i32::try_from(i).ok())
                .unwrap_or(0),
        );
        if let opal_model::Body::Countdown { content, .. } = &item.body {
            model.set_countdown_mode(match (&content.until, content.seconds) {
                (Some(_), _) => 0,
                (None, Some(_)) => 1,
                (None, None) => 2,
            });
            model.set_countdown_until(content.until.clone().unwrap_or_default().into());
            model.set_countdown_until_seconds(until_seconds(content.until.as_deref()));
            model.set_countdown_length_seconds(super::service::whole_seconds(content.seconds));
            model.set_countdown_length(
                content
                    .seconds
                    .map_or_else(String::new, super::service::clock)
                    .into(),
            );
            model.set_countdown_heading(content.heading.clone().unwrap_or_default().into());
            model.set_countdown_finished(content.finished.clone().unwrap_or_default().into());
        }
        if let Some(core) = item.body.song_core() {
            model.set_alternative_titles(strings(core.alternate_titles.clone()));
            model.set_copyright(core.copyright.clone().unwrap_or_default().into());
            model.set_ccli(core.ccli.clone().unwrap_or_default().into());
            let (keys, index) = key_choices(
                text,
                "editor-no-key",
                core.key.as_deref(),
                super::chords::notation(view.chords.notation),
            );
            model.set_keys(strings(keys));
            model.set_key_index(index);
            model.set_tempo(core.tempo.map_or_default(|t| t.to_string()).into());
            if let opal_model::Body::Song { content, .. } = &item.body {
                model.set_cover_index(match content.cover {
                    Some(true) => 1,
                    Some(false) => 2,
                    None => 0,
                });
            }
            model.set_topics(strings(core.topics.clone()));
            model.set_authors(ModelRc::new(VecModel::from(
                core.authors
                    .iter()
                    .map(|author| EditorAuthor {
                        name: author.name.as_str().into(),
                        role: author
                            .role
                            .as_ref()
                            .and_then(|role| ROLES.iter().position(|r| *r == role.as_str()))
                            .map_or(0, |i| to_i32(i + 1)),
                    })
                    .collect::<Vec<_>>(),
            )));
            model.set_songbooks(ModelRc::new(VecModel::from(
                core.songbooks
                    .iter()
                    .map(|book| EditorBook {
                        name: book.name.as_str().into(),
                        entry: book.entry.clone().unwrap_or_default().into(),
                    })
                    .collect::<Vec<_>>(),
            )));
        }
        drop(view);
        self.show_detail_cards();
    }

    fn show_style_list(&self) {
        let view = self.editor.borrow();
        let mut styles = vec![
            self.text.text("editor-apply-style"),
            self.text.text("editor-no-style"),
        ];
        styles.extend(view.styles.values().map(|style| style.name.clone()));
        // Position 0 is the list's title; 1 removes the style.
        let model = self.editor_model();
        model.set_styles(strings(styles));
        model.set_style_index(0);
        drop(view);
        self.show_style_items();
    }

    fn show_words(&self) {
        let text = &self.text;
        let model = self.editor_model();
        model.set_has_slide_picture(false);
        self.editor.borrow_mut().picture_of = None;
        let (sheet, types) = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            if draft.item().body.lyrics().is_none() {
                return;
            }
            (
                draft.sheet(&SheetOf::Words, &view.names),
                section_types(Some(draft)),
            )
        };
        model.set_section_types(strings(
            types
                .iter()
                .map(|t| {
                    let id = format!("editor-type-{t}");
                    if text.has(&id) {
                        text.text(&id)
                    } else {
                        t.clone()
                    }
                })
                .collect(),
        ));
        model.set_words_text(sheet.into());
        let order = {
            let view = self.editor.borrow();
            match &view.typed_order {
                Some((0, as_typed)) => as_typed.clone(),
                _ => view.draft.as_ref().map_or_default(|d| d.typed_order(0)),
            }
        };
        model.set_verse_order(order.as_str().into());
        self.show_order_tags();
        self.show_order_messages();
        self.show_sheet_lines();
        self.show_current_section();
    }

    /// The words sheet's section bands: each heading line's section type
    /// and number, laid out with the words.
    fn show_sheet_lines(&self) {
        let bands: Vec<(usize, i32, i32, bool)> = {
            let model = self.editor_model();
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            let Some(lyrics) = draft.item().body.lyrics() else {
                return;
            };
            let text = model.get_words_text();
            draft
                .sheet_line_marks(&SheetOf::Words, &view.names, &text)
                .iter()
                .enumerate()
                .filter(|(_, mark)| mark.heading)
                .filter_map(|(line, mark)| {
                    let section = lyrics.sections.get(mark.block?)?;
                    Some((
                        line,
                        colour_of(section.section_type.as_str()),
                        section_step(section.id.as_str()),
                        false,
                    ))
                })
                .collect()
        };
        self.words_bands(0, bands);
    }

    /// How sections are named in sheets.
    pub(super) fn editor_names(&self) -> Names {
        self.editor.borrow().names.clone()
    }

    /// The sheet `place` stands for: 0 the words, 1 the selected
    /// arrangement.
    pub(super) fn sheet_of(&self, place: i32) -> Option<SheetOf> {
        match place {
            0 => Some(SheetOf::Words),
            1 => Some(SheetOf::Arrangement(self.editor.borrow().variation)),
            _ => None,
        }
    }

    /// Which lines of `text`, typed in sheet `place`, are section headings
    /// (which spelling leaves alone): one for each line.
    pub(super) fn sheet_headings(&self, place: i32, text: &str) -> Vec<bool> {
        if place == super::words_box::IMPORT_SHEET {
            return crate::editing::sheet::line_marks(text, &|line| self.import_heading(line))
                .into_iter()
                .map(|mark| mark.heading)
                .collect();
        }
        let Some(of) = self.sheet_of(place) else {
            return Vec::new();
        };
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else {
            return Vec::new();
        };
        draft
            .sheet_line_marks(&of, &view.names, text)
            .into_iter()
            .map(|mark| mark.heading)
            .collect()
    }

    /// The text in sheet `place` as it is on screen: Import song's, or
    /// the words, the one sheet typed in.
    pub(super) fn sheet_text(&self, place: i32) -> String {
        if place == super::words_box::IMPORT_SHEET {
            return self
                .import_song
                .borrow()
                .as_ref()
                .map_or_else(String::new, |view| {
                    view.window()
                        .global::<crate::ImportSongModel<'_>>()
                        .get_words()
                        .to_string()
                });
        }
        self.editor_model().get_words_text().to_string()
    }

    /// Puts `words` in place of the song's words, as one step for Undo,
    /// as if they had been pasted over the whole sheet.
    pub(super) fn replace_editor_words(&self, words: &str) {
        self.editor_model().set_words_text(words.into());
        self.editor.borrow_mut().words_len = 0;
        self.editor_sheet_edited(0, words);
    }

    fn editor_sheet_edited(&self, place: i32, value: &str) {
        let Some(of) = self.sheet_of(place) else {
            return;
        };
        let names = self.editor.borrow().names.clone();
        // Words pasted in (many characters at once) may carry section
        // labels as other programs and websites write them, such as
        // "[Verse 1]" or "Chorus:": they become headings.
        let mut pasted = false;
        if place == 0 {
            let before = std::mem::replace(&mut self.editor.borrow_mut().words_len, value.len());
            pasted = value.len() > before + 8;
            if pasted {
                let name = |kind: &str| names.type_name(kind);
                let cursor = self.editor.borrow().cursor[0].1.min(value.len());
                if let Some((labelled, cursor)) = pasted_labels(value, cursor, &name) {
                    let model = self.editor_model();
                    model.set_words_text(labelled.as_str().into());
                    {
                        let mut view = self.editor.borrow_mut();
                        view.words_len = labelled.len();
                        view.cursor[0] = (cursor, cursor);
                    }
                    self.editor_sheet_edited(0, &labelled);
                    model.set_jump_offset(to_i32(cursor));
                    model.set_jump_request(model.get_jump_request().wrapping_add(1));
                    return;
                }
            }
        }
        // Typing is undone a burst at a time; anything pasted, on its own.
        let run = if pasted {
            String::new()
        } else {
            format!("sheet-{place}")
        };
        if pasted {
            self.editor.borrow_mut().history.end_run();
        }
        self.edit_run(&run, Shown::Status, |draft| {
            draft.set_sheet(&of, value, &names);
        });
        if place == 0 {
            self.show_sheet_lines();
            self.show_order_tags();
            self.show_order_messages();
            self.show_current_section();
        }
        self.words_lay_out(place);
    }

    /// The words, changed other than by typing (Replace), shown in the
    /// sheet and everything that follows from them.
    pub(super) fn words_set(&self, text: &str) {
        self.editor_model().set_words_text(text.into());
        self.editor.borrow_mut().words_len = text.len();
        self.show_sheet_lines();
        self.show_order_tags();
        self.show_order_messages();
        self.show_current_section();
        self.words_lay_out(0);
    }

    pub(super) fn editor_cursor(&self, place: i32, anchor: i32, cursor: i32) {
        self.editor.borrow_mut().cursor[to_index(place).min(2)] =
            (to_index(anchor), to_index(cursor));
        if place == 0 {
            self.editor.borrow_mut().caret_in_words = true;
            self.show_current_section();
        }
    }

    /// Puts a section, a slide or an optional break into the words at the
    /// cursor, in the sheet's own syntax, and moves the cursor after it.
    fn editor_insert(&self, what: Insert) {
        let model = self.editor_model();
        let text = model.get_words_text().to_string();
        let (insert, cursor) = {
            let view = self.editor.borrow();
            if view.draft.is_none() {
                return;
            }
            let mut at = view.cursor[0].1.min(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            // New sections and slides start on a line of their own, after
            // an empty line; a break goes on a line of its own.
            let before = &text[..at];
            let gap = |blank: bool| {
                if before.is_empty() || before.ends_with("\n\n") {
                    ""
                } else if before.ends_with('\n') {
                    if blank { "\n" } else { "" }
                } else if blank {
                    "\n\n"
                } else {
                    "\n"
                }
            };
            let insert = match what {
                Insert::Slide => gap(true).to_owned(),
                Insert::Break => format!("{}{}\n", gap(false), crate::editing::lines::BREAK_LINE),
            };
            (insert, at)
        };
        if insert.is_empty() {
            return;
        }
        let mut words = text;
        words.insert_str(cursor, &insert);
        let after = cursor + insert.len();
        model.set_words_text(words.as_str().into());
        self.editor.borrow_mut().cursor[0] = (after, after);
        self.editor_sheet_edited(0, &words);
        model.set_jump_offset(to_i32(after));
        model.set_jump_request(model.get_jump_request().wrapping_add(1));
    }

    /// Puts in a section of type `kind` (its place in the type list): with
    /// the caret in the words, its heading goes at the start of the
    /// caret's line, which becomes the section's first line; otherwise at
    /// the end, on a new line. With Automatic numbering on it takes the
    /// number that keeps its type in ascending order from the top, and the
    /// sections below are renumbered, their headings with them, along with
    /// every verse order and arrangement that names them; off, it has no
    /// number. One step for Undo.
    #[allow(clippy::too_many_lines, reason = "one edit, step by step")]
    fn editor_insert_section(&self, kind: usize) {
        let model = self.editor_model();
        let numbered = model.get_section_numbering();
        let mut text = model.get_words_text().to_string();
        let (names, section_type, offset, caret) = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            if draft.is_read_only() {
                return;
            }
            let types = section_types(Some(draft));
            let Some(kind) = types.get(kind) else { return };
            let mut caret = view.cursor[0].1.min(text.len());
            while !text.is_char_boundary(caret) {
                caret -= 1;
            }
            let offset = if view.caret_in_words && !text.trim().is_empty() {
                text[..caret].rfind('\n').map_or(0, |i| i + 1)
            } else {
                text.len()
            };
            (
                view.names.clone(),
                SectionType::from(kind.as_str()),
                offset,
                caret,
            )
        };
        let place = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .map_or(0, |d| d.section_place(&names, &text, offset));
        let mut renames = std::collections::BTreeMap::new();
        let heading = if numbered {
            // Worked out on a copy first: the draft changes below, in one
            // step with the words.
            let Some(mut lyrics) = self
                .editor
                .borrow()
                .draft
                .as_ref()
                .and_then(|d| d.item().body.lyrics().cloned())
            else {
                return;
            };
            let number = lyrics.number_for_new(&section_type, place);
            renames = lyrics.renumber_from(&section_type, place, number);
            let id = Draft::numbered_id(&section_type, number);
            sheet::default_heading(&names, section_type.as_str(), id.as_str())
        } else {
            names.type_name(section_type.as_str())
        };
        // The headings of the sections renumbered follow their new ids.
        if !renames.is_empty() {
            let headings: Vec<(String, String)> = renames
                .iter()
                .map(|(old, new)| {
                    (
                        sheet::default_heading(&names, section_type.as_str(), old.as_str())
                            .to_lowercase(),
                        sheet::default_heading(&names, section_type.as_str(), new.as_str()),
                    )
                })
                .collect();
            text = text
                .split_inclusive('\n')
                .map(|line| {
                    let words = sheet::clean(line.trim()).to_lowercase();
                    match headings.iter().find(|(old, _)| *old == words) {
                        Some((_, new)) => {
                            let end = if line.ends_with('\n') { "\n" } else { "" };
                            format!("{new}{end}")
                        }
                        None => line.to_owned(),
                    }
                })
                .collect();
        }
        let offset = offset.min(text.len());
        let before = &text[..offset];
        // A section starts after an empty line, on a line of its own.
        let gap = if before.is_empty() || before.ends_with("\n\n") {
            ""
        } else if before.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        let insert = format!("{gap}{heading}\n");
        text.insert_str(offset, &insert);
        // The caret stays on the line it was on, now under the heading.
        let after = if offset < caret {
            caret + insert.len()
        } else {
            offset + insert.len()
        }
        .min(text.len());
        model.set_words_text(text.as_str().into());
        {
            let mut view = self.editor.borrow_mut();
            view.cursor[0] = (after, after);
            view.words_len = text.len();
            view.history.end_run();
        }
        self.edit(Shown::Status, |draft| {
            if numbered {
                draft.renumber_for_new(&section_type, place);
            }
            draft.set_sheet(&SheetOf::Words, &text, &names);
        });
        self.show_sheet_lines();
        self.show_order_tags();
        self.show_order_messages();
        self.show_current_section();
        self.words_lay_out(0);
        model.set_jump_offset(to_i32(after));
        model.set_jump_request(model.get_jump_request().wrapping_add(1));
    }

    /// Makes the slide beside the words draw again the next time it is
    /// shown: what it is drawn with (the library's styles) changed.
    pub(super) fn forget_slide_picture(&self) {
        self.editor.borrow_mut().picture_of = None;
    }

    /// The slide beside the words, drawn with the item's theme, when the
    /// slide or the words have changed since it was last drawn. A new item
    /// starts without one.
    fn show_slide_picture(&self, current: Option<(usize, usize, usize)>, words: &str) {
        // On a heading line (no slide under the cursor), the last slide
        // drawn stays.
        let Some(current) = current else {
            return;
        };
        self.editor.borrow_mut().place = Some(current);
        let revision = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .map_or(0, Draft::revision);
        let key = (current, words.to_owned(), revision);
        let (typing, timer) = {
            let view = self.editor.borrow();
            if view.picture_of.as_ref() == Some(&key) {
                return;
            }
            let typing = view
                .picture_of
                .as_ref()
                .is_some_and(|(_, drawn, _)| drawn != words);
            (typing, view.picture_timer.clone())
        };
        if !typing {
            timer.stop();
            self.editor.borrow_mut().picture_due = None;
            self.draw_slide_picture(key);
            return;
        }
        // Typing: drawn once the keys pause, so they never wait for it.
        self.editor.borrow_mut().picture_due = Some(key);
        let weak = self.this.clone();
        timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(150),
            move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        let due = operator.editor.borrow_mut().picture_due.take();
                        if let Some(key) = due {
                            operator.draw_slide_picture(key);
                        }
                    }
                });
            },
        );
    }

    /// Draws slide `key.0` from words `key.1` beside the words.
    /// The size the slide beside the words is drawn at: the screens' shape,
    /// as sharp as the theme editor's canvas, since the slide can have a
    /// column of its own.
    pub(super) fn slide_picture_size(&self) -> (u32, u32) {
        let aspect = self
            .window
            .global::<crate::LiveModel<'_>>()
            .get_picture_aspect();
        let aspect = if aspect.is_finite() && aspect > 0.1 {
            f64::from(aspect)
        } else {
            16.0 / 9.0
        };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a shape near 16:9, scaled to whole thousands"
        )]
        let (w, h) = ((aspect * 1000.0).round().max(1.0) as u32, 1000);
        super::theme_editor::size_for(w, h, 640_000.0)
    }

    fn draw_slide_picture(&self, key: PictureKey) {
        let model = self.editor_model();
        let current = key.0;
        let root = self
            .library
            .borrow()
            .info()
            .map(|info| std::path::PathBuf::from(info.root));
        let size = self.slide_picture_size();
        let item = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .map(|d| d.item().clone());
        if let Some(item) = &item {
            self.play_item_video(item);
        }
        let picture = {
            let mut view = self.editor.borrow_mut();
            let view = &mut *view;
            let Some(draft) = &view.draft else { return };
            let theme = view.theme.as_ref().map(|(item, source)| (item, *source));
            view.theme_editor.previewer.item_slide(
                draft.item(),
                theme,
                root.as_deref(),
                current,
                size,
            )
        };
        let part = picture.as_ref().map_or((0, 1), |(_, part)| *part);
        model.set_has_slide_picture(picture.is_some());
        if let Some((picture, _)) = picture {
            model.set_slide_picture(picture);
        }
        self.show_slide_part(part);
        self.follow_editor_video();
        self.editor.borrow_mut().picture_of = Some(key);
    }

    /// Marks the slide beside the words as part `part.0` (from 0) of
    /// `part.1` when its words flow onto more than one slide.
    pub(super) fn show_slide_part(&self, (part, parts): (usize, usize)) {
        let model = self.editor_model();
        if parts > 1 {
            let (part, parts) = ((part + 1).to_string(), parts.to_string());
            let args = [("part", part.as_str()), ("parts", parts.as_str())];
            model.set_slide_part(self.text.text_with("editor-slide-part", &args).into());
            model
                .set_slide_part_label(self.text.text_with("editor-slide-part-label", &args).into());
        } else {
            model.set_slide_part(SharedString::new());
            model.set_slide_part_label(SharedString::new());
        }
    }

    /// Every section as "V1  Verse 1", for adding to a typed order.
    fn show_order_tags(&self) {
        let tags: Vec<String> = {
            let view = self.editor.borrow();
            let Some(lyrics) = view.draft.as_ref().and_then(|d| d.item().body.lyrics()) else {
                return;
            };
            lyrics
                .sections
                .iter()
                .map(|section| {
                    format!(
                        "{}  {}",
                        opal_model::order_tag(&lyrics.sections, section),
                        Draft::heading(section, &view.names)
                    )
                })
                .collect()
        };
        self.editor_model().set_order_tags(strings(tags));
    }

    /// What the words' cursor is in: its section's properties, the marks
    /// the words there have, and the slide, drawn beside the words.
    #[allow(clippy::too_many_lines, reason = "one step after another")]
    pub(super) fn show_current_section(&self) {
        let model = self.editor_model();
        let text = model.get_words_text();
        let (current, section, run, points) = {
            let view = self.editor.borrow();
            let Some(draft) = &view.draft else { return };
            let Some(lyrics) = draft.item().body.lyrics() else {
                return;
            };
            let blocks = draft.sheet_blocks(&SheetOf::Words, &view.names, &text);
            // The cursor can be from before the last edit (deleting a line
            // break, say), so keep it inside the text and off the middle of
            // a character.
            let cursor = text.as_str().floor_char_boundary(view.cursor[0].1);
            let located = sheet::locate(&blocks, cursor);
            let current = located.map(|(section, slide, _)| (section, slide));
            let line = cursor_line(lyrics, located, draft.chord_view());
            // The section the cursor is in, even on its heading.
            let section = draft.section_at(&text, cursor, &view.names);
            let run = located.and_then(|(s, n, offset)| {
                let slide = lyrics.sections.get(s)?.slides.get(n)?;
                lines::run_at_in(slide, offset, draft.chord_view())
            });
            let section_info = section.and_then(|index| {
                let section = lyrics.sections.get(index)?;
                let types = section_types(Some(draft));
                Some((
                    index,
                    Draft::heading(section, &view.names),
                    section.id.as_str().to_owned(),
                    types
                        .iter()
                        .position(|t| t == section.section_type.as_str())
                        .map_or(0, to_i32),
                ))
            });
            let overrides = BTreeMap::new();
            let sources = StyleSources {
                theme_overrides: &overrides,
                library: &view.styles,
                fallbacks: &draft.item().style_fallbacks,
                palette: None,
            };
            let run = run.map(|run| {
                let resolved = resolve_marks(&run, &sources).marks;
                (run.marks, resolved)
            });
            // The theme's size for the words here, which a run's own size
            // is relative to.
            let points = current.and_then(|(s, n)| {
                words_points(
                    &self.text,
                    draft.item(),
                    view.theme.as_ref().map(|(theme, source)| (theme, *source)),
                    (&lyrics.sections.get(s)?.id, n),
                )
            });
            (
                current.map(|(s, n)| (s, n, line)),
                section_info,
                run,
                points,
            )
        };
        let points = points.filter(|p| *p > 0.0).unwrap_or(DEFAULT_WORDS_POINTS);
        self.editor.borrow_mut().words_points = points;
        #[allow(clippy::cast_possible_truncation, reason = "a font size")]
        model.set_words_points(points.round() as f32);
        if let Some((index, heading, id, kind)) = &section {
            model.set_current_section(to_i32(*index));
            model.set_section_heading(heading.as_str().into());
            model.set_section_id(id.as_str().into());
            model.set_section_type_index(*kind);
        } else {
            model.set_current_section(-1);
            model.set_section_heading(SharedString::new());
            model.set_section_id(SharedString::new());
        }
        model.set_can_format(current.is_some());
        let (own, resolved) = run.unwrap_or_default();
        let on = |property: MarkProperty| lines::get_flag(&resolved, property) == Some(true);
        let caps = resolved.caps.clone();
        model.set_marks_on(ModelRc::new(VecModel::from(vec![
            on(MarkProperty::Bold),
            on(MarkProperty::Italic),
            on(MarkProperty::Underline),
            on(MarkProperty::Strikethrough),
            on(MarkProperty::Superscript),
            on(MarkProperty::Subscript),
            caps == Some(opal_model::text::Caps::All),
            caps == Some(opal_model::text::Caps::Small),
        ])));
        model.set_run_colour(own.color.clone().unwrap_or_default().into());
        model.set_run_highlight(own.highlight.clone().unwrap_or_default().into());
        model.set_run_size(
            own.size
                .map_or_else(String::new, |size| format!("{}", (size * points).round()))
                .into(),
        );
        model.set_run_font(own.font.clone().unwrap_or_default().into());
        // On a heading, the section's first slide.
        let shown = current.or_else(|| section.as_ref().map(|(index, ..)| (*index, 0, 0)));
        self.show_slide_picture(shown, &text);
        // The slide properties follow the slide shown.
        let slide = shown.and_then(|(section, index, _)| {
            let view = self.editor.borrow();
            let lyrics = view.draft.as_ref()?.item().body.lyrics()?;
            Some((lyrics.sections.get(section)?.id.clone(), index))
        });
        if slide.is_some() || self.editor.borrow().slide.current.is_none() {
            self.editor.borrow_mut().slide.current = slide;
        }
        self.show_slide_props();
    }

    fn editor_section_heading(&self, index: usize, heading: &str) {
        let names = self.editor.borrow().names.clone();
        self.edit(Shown::Words, |draft| {
            let Some(section) = draft
                .item()
                .body
                .lyrics()
                .and_then(|l| l.sections.get(index))
            else {
                return;
            };
            let default =
                sheet::default_heading(&names, section.section_type.as_str(), section.id.as_str());
            let heading = sheet::clean(heading);
            let label = if heading == default { "" } else { heading };
            draft.set_section_label(index, label);
        });
    }

    fn editor_section_type(&self, index: usize, choice: i32) {
        let types = section_types(self.editor.borrow().draft.as_ref());
        if let Some(section_type) = types.get(to_index(choice)) {
            let section_type = SectionType::from(section_type.as_str());
            self.edit(Shown::Words, |draft| {
                draft.set_section_type(index, section_type);
            });
        }
    }

    fn show_style(&self) {
        let model = self.editor_model();
        if self.editor.borrow().theme_editor.installed.is_none() {
            let installed = opal_render::fonts::installed_families();
            self.editor.borrow_mut().theme_editor.installed = Some(installed);
        }
        // The fonts once; after a change only the values are shown again.
        if model.get_fonts().row_count() == 0 {
            model.set_fonts(ModelRc::new(VecModel::from(
                self.editor
                    .borrow()
                    .theme_editor
                    .installed
                    .iter()
                    .flatten()
                    .map(|name| SharedString::from(name.as_str()))
                    .collect::<Vec<_>>(),
            )));
        }
        let view = self.editor.borrow();
        let Some(Item {
            body: opal_model::Body::Style { content, .. },
            ..
        }) = view.draft.as_ref().map(Draft::item)
        else {
            return;
        };
        let marks = &content.marks.marks;
        model.set_flags(ModelRc::new(VecModel::from(
            FLAGS
                .iter()
                .map(|flag| match lines::get_flag(marks, *flag) {
                    None => 0,
                    Some(true) => 1,
                    Some(false) => 2,
                })
                .collect::<Vec<i32>>(),
        )));
        model.set_colour(marks.color.clone().unwrap_or_default().into());
        model.set_highlight(marks.highlight.clone().unwrap_or_default().into());
        model.set_size(marks.size.map_or_default(|s| s.to_string()).into());
        model.set_font(marks.font.clone().unwrap_or_default().into());
        model.set_style_caps(match &marks.caps {
            None => 0,
            Some(Caps::All) => 2,
            Some(Caps::Small) => 3,
            Some(_) => 1,
        });
        model.set_letter_spacing(
            marks
                .letter_spacing
                .map_or_else(String::new, |v| {
                    crate::editing::theme::round(v * 100.0, 2).to_string()
                })
                .into(),
        );
        model.set_line_height(
            marks
                .line_height
                .map_or_else(String::new, |v| v.to_string())
                .into(),
        );
        // The weights the style's font has (the bundled font's when the
        // style leaves the font to the theme), each drawn at its weight.
        let family = marks
            .font
            .clone()
            .unwrap_or_else(|| opal_render::fonts::FALLBACK_FAMILIES[0].to_owned());
        let weight = marks.weight;
        drop(view);
        let weights = opal_render::fonts::family_weights(&family);
        let theme_model = self.editor_window.global::<crate::ThemeEditorModel<'_>>();
        theme_model.set_weights(strings(
            weights
                .iter()
                .map(|w| {
                    self.text.text(&format!(
                        "theme-editor-weight-{}",
                        crate::editing::theme::weight_name(*w)
                    ))
                })
                .collect(),
        ));
        #[allow(clippy::cast_possible_truncation, reason = "100 to 900")]
        theme_model.set_weight_values(ModelRc::new(VecModel::from(
            weights.iter().map(|w| *w as i32).collect::<Vec<_>>(),
        )));
        theme_model.set_weight_family(family.as_str().into());
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_possible_wrap,
            reason = "a few weights"
        )]
        model.set_style_weight_index(weight.map_or(-1, |w| {
            crate::editing::theme::weight_index(&weights, w) as i32
        }));
        self.show_style_preview();
    }

    fn show_style_preview(&self) {
        let view = self.editor.borrow();
        let Some(Item {
            body: opal_model::Body::Style { content, .. },
            ..
        }) = view.draft.as_ref().map(Draft::item)
        else {
            return;
        };
        let sample = self.text.text("editor-style-preview");
        let markdown = markdown_run(&sample, &content.marks.marks);
        let preview = slint::StyledText::from_markdown(&markdown)
            .unwrap_or_else(|_| slint::StyledText::from_plain_text(&sample));
        self.editor_model().set_style_preview(preview);
    }
}

/// The tabs an item of `kind` has, by position.
/// The History page's number, past the pages `tabs_for` lists.
const HISTORY_TAB: i32 = 6;

fn tabs_for(kind: &str) -> Vec<i32> {
    match kind {
        "song" => vec![1, 0, 2, 3],
        // Custom slides have no arrangements.
        "slides" => vec![1, 0, 3],
        "style" | "loop" => vec![1, 0],
        "theme" => vec![5, 0],
        _ => vec![0],
    }
}

/// The role at `index` of the role list, whose first entry is "not given".
fn role_at(index: i32) -> Option<AuthorRole> {
    usize::try_from(index - 1)
        .ok()
        .and_then(|i| ROLES.get(i))
        .map(|role| AuthorRole::from(*role))
}

/// What to say about a typed order, and how much it matters: 0
/// information, 1 caution, 2 error.
fn order_message(text: &opal_i18n::Localiser, problems: &OrderProblems) -> (String, i32) {
    if !problems.unknown.is_empty() {
        let quoted = problems.unknown.join(", ");
        return (
            text.text_with(
                "editor-verse-order-unknown",
                &[
                    ("count", &problems.unknown.len().to_string()),
                    ("tags", &quoted),
                    ("valid", &problems.valid.join(", ")),
                ],
            ),
            2,
        );
    }
    if problems.empty {
        return (text.text("editor-verse-order-none"), 1);
    }
    if !problems.unused.is_empty() {
        return (
            text.text_with(
                "editor-verse-order-unused",
                &[("tags", &problems.unused.join(", "))],
            ),
            1,
        );
    }
    (String::new(), 0)
}

/// Whether `text` is a colour as `#rrggbb` or `#rrggbbaa`.
fn is_colour(text: &str) -> bool {
    text.strip_prefix('#')
        .is_some_and(|hex| matches!(hex.len(), 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The colour a section type is shown in: its place in the list of types
/// (anything else is grey).
/// A countdown's end time (`HH:MM`) as seconds after midnight for the time
/// field, or -1 when it has none or doesn't read.
pub(super) fn until_seconds(until: Option<&str>) -> i32 {
    until
        .and_then(opal_model::countdown::parse_time_of_day)
        .and_then(|seconds| i32::try_from(seconds).ok())
        .unwrap_or(-1)
}

pub(super) fn colour_of(section_type: &str) -> i32 {
    SECTION_TYPES
        .iter()
        .position(|t| *t == section_type)
        .map_or(to_i32(SECTION_TYPES.len()), to_i32)
}

/// Which shade of its type's colour a section has (`SectionColours.shade`,
/// as in Preview and Live): the number in its id less one (`v3` is 2).
fn section_step(id: &str) -> i32 {
    let number: String = id
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    number.parse::<i32>().map_or(0, |n| (n - 1).max(0))
}

fn to_index(value: i32) -> usize {
    usize::try_from(value).unwrap_or(0)
}

pub(super) fn to_i32(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// The size of the words at a slide of `item` as its theme sets them, in
/// points (on a screen 1080 pixels high), before any of the words' own
/// sizes.
fn words_points(
    text: &opal_i18n::Localiser,
    item: &Item,
    theme: Option<(&Item, opal_model::theme::ThemeSource)>,
    (section, slide): (&opal_model::SectionId, usize),
) -> Option<f64> {
    use opal_model::theme::{
        Canvas, Placeholder, Target, Theme, ThemeContent, ThemeSource, lay_out,
    };
    let basic = ThemeContent::basic();
    let builtin_title = text.text("editor-theme-builtin");
    let theme = theme
        .and_then(|(theme, source)| Some(Theme::from_item(theme)?.picked_by(source)))
        .unwrap_or_else(|| Theme::unsaved(&builtin_title, &basic).picked_by(ThemeSource::Builtin));
    let target = Target::item(item).slide(section, slide);
    // Measured at 1080p, so pixels read as points.
    let resolved = lay_out(theme, &target, &Canvas::new(1920.0, 1080.0));
    let layer = resolved.placeholder(&Placeholder::Lyrics)?;
    Some(crate::editing::theme::text_look(layer, resolved.canvas).size)
}

/// A key as `notation` writes it (`Hm` in German), with real sharps and
/// flats (`E♭`, `F♯m`); text that is not a key as it is. Files keep `#`
/// and `b`.
pub(super) fn key_name(key: &str, notation: opal_model::Notation) -> String {
    opal_model::Key::parse(key).map_or_else(
        |_| key.to_owned(),
        |key| {
            notation
                .key_name(key)
                .char_indices()
                .map(|(at, c)| match c {
                    '#' => '♯',
                    'b' if at > 0 => '♭',
                    c => c,
                })
                .collect()
        },
    )
}

/// The key at `index` of a key list whose first entry is "none".
pub(super) fn key_at(index: i32) -> Option<String> {
    usize::try_from(index - 1)
        .ok()
        .and_then(|i| KEYS.get(i))
        .map(|key| (*key).to_owned())
}

/// A key list starting with `none`, and the position of `key` in it. A key
/// not in [`KEYS`] is listed too, so it is shown as written.
pub(super) fn key_choices(
    text: &opal_i18n::Localiser,
    none: &str,
    key: Option<&str>,
    notation: opal_model::Notation,
) -> (Vec<String>, i32) {
    let mut keys = vec![text.text(none)];
    keys.extend(KEYS.iter().map(|k| key_name(k, notation)));
    let index = match key {
        None => 0,
        Some(key) => {
            if let Some(i) = KEYS.iter().position(|k| *k == key) {
                to_i32(i + 1)
            } else {
                keys.push(key.to_owned());
                to_i32(keys.len() - 1)
            }
        }
    };
    (keys, index)
}

/// The section types to offer: the known ones, and any others the item
/// uses.
fn section_types(draft: Option<&Draft>) -> Vec<String> {
    let mut types: Vec<String> = SECTION_TYPES.iter().map(|t| (*t).to_owned()).collect();
    if let Some(lyrics) = draft.and_then(|d| d.item().body.lyrics()) {
        for section in &lyrics.sections {
            let name = section.section_type.as_str();
            if !types.iter().any(|t| t == name) {
                types.push(name.to_owned());
            }
        }
    }
    types
}

/// `text` with `marks`, as Markdown with the HTML tags styled text allows.
/// A style's number as typed: `None` for empty (not set), the number if
/// `fits` takes it, and an error for anything else.
fn style_number(value: &str, fits: impl Fn(f64) -> bool) -> Result<Option<f64>, ()> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    value
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && fits(*v))
        .map(Some)
        .ok_or(())
}

fn markdown_run(text: &str, marks: &Marks) -> String {
    let core = text.trim();
    if core.is_empty() {
        return escape_markdown(text);
    }
    let start = text.find(core).unwrap_or(0);
    let (before, after) = (&text[..start], &text[start + core.len()..]);
    // All caps draws as capitals; the preview has no other capitals,
    // weights or spacing, so a weight of semibold or more shows as bold.
    let core_text = if marks.caps == Some(Caps::All) {
        core.to_uppercase()
    } else {
        core.to_owned()
    };
    let mut out = escape_markdown(&core_text);
    if marks.i == Some(true) {
        out = format!("*{out}*");
    }
    if marks.b == Some(true) || marks.weight.is_some_and(|w| w >= 600.0) {
        out = format!("**{out}**");
    }
    if marks.s == Some(true) {
        out = format!("~~{out}~~");
    }
    if marks.u == Some(true) {
        out = format!("<u>{out}</u>");
    }
    if let Some(colour) = marks
        .color
        .as_deref()
        .filter(|c| opal_model::text::is_colour(c))
    {
        out = format!("<font color=\"{colour}\">{out}</font>");
    }
    format!("{}{out}{}", escape_markdown(before), escape_markdown(after))
}

fn escape_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The line of words the cursor is on (`located`: its section, slide and
/// place in the slide), for the part of a slide whose words flow onto more
/// than one.
fn cursor_line(
    lyrics: &opal_model::LyricContent,
    located: Option<(usize, usize, usize)>,
    view: lines::ChordView,
) -> usize {
    located.map_or(0, |(s, n, offset)| {
        lyrics
            .sections
            .get(s)
            .and_then(|section| section.slides.get(n))
            .map_or(0, |slide| lines::words_line_at(slide, offset, view))
    })
}

/// A line that is only a section label as lyrics are often written
/// ("[Verse 1]", "(Chorus)", "CHORUS:", "Pre Chorus 2"), as the heading
/// Opal writes for it ("Verse 1"); `None` for any other line. `name`
/// gives a section type's name.
fn section_label(line: &str, name: &dyn Fn(&str) -> String) -> Option<String> {
    let trimmed = line.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .or_else(|| {
            trimmed
                .strip_prefix('(')
                .and_then(|rest| rest.strip_suffix(')'))
        });
    let bracketed = inner.is_some();
    let label = inner.unwrap_or(trimmed).trim();
    let colon = label.ends_with(':');
    let label = label.trim_end_matches(':').trim();
    // Its words, and a number at the end if it has one.
    let (words, number) = match label.rsplit_once(' ') {
        Some((words, number)) if number.chars().all(|c| c.is_ascii_digit()) => {
            (words.trim(), Some(number))
        }
        _ => (label, None),
    };
    let plain: String = words
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    let kind = match plain.as_str() {
        "verse" => "verse",
        "chorus" | "refrain" => "chorus",
        "prechorus" => "pre-chorus",
        "bridge" => "bridge",
        "intro" => "intro",
        "ending" | "outro" => "ending",
        "tag" => "tag",
        "instrumental" | "interlude" => "instrumental",
        _ => return None,
    };
    let heading = match number {
        Some(number) => format!("{} {number}", name(kind)),
        None => name(kind),
    };
    // A plain line that already reads as the heading is left alone.
    (bracketed || colon || trimmed != heading).then_some(heading)
}

/// `words` with each line that is only a section label made a heading,
/// and where `cursor` is afterwards; `None` when no line changes.
fn pasted_labels(
    words: &str,
    cursor: usize,
    name: &dyn Fn(&str) -> String,
) -> Option<(String, usize)> {
    let mut out = String::with_capacity(words.len());
    // The cursor's place in `out`, once the line it is in (or after) has
    // been written.
    let mut moved = None;
    let mut changed = false;
    let mut at = 0;
    for line in words.split('\n') {
        if at > 0 {
            out.push('\n');
        }
        let end = at + line.len();
        let start = out.len();
        if let Some(heading) = section_label(line, name) {
            changed = true;
            out.push_str(&heading);
            // In a label that changed, the cursor goes to its end.
            if moved.is_none() && cursor <= end {
                moved = Some(out.len());
            }
        } else {
            out.push_str(line);
            if moved.is_none() && cursor <= end {
                moved = Some(start + cursor.saturating_sub(at));
            }
        }
        at = end + 1;
    }
    changed.then(|| {
        let mut moved = moved.unwrap_or(out.len()).min(out.len());
        while !out.is_char_boundary(moved) {
            moved -= 1;
        }
        (out, moved)
    })
}

/// The colour of `picture` at a point of it, each way 0 to 1, as
/// `#rrggbb`: what the slide shows there, so a see-through point is over
/// the frame's black. Empty outside the picture, or for one with no
/// pixels to read.
fn colour_at(picture: &slint::Image, x: f32, y: f32) -> String {
    let Some(pixels) = picture.to_rgba8() else {
        return String::new();
    };
    let (width, height) = (pixels.width(), pixels.height());
    if width == 0 || height == 0 || !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
        return String::new();
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a point inside the picture"
    )]
    let (column, row) = (
        ((x * width as f32) as u32).min(width - 1),
        ((y * height as f32) as u32).min(height - 1),
    );
    let pixel = pixels.as_slice()[(row * width + column) as usize];
    let over_black = |part: u8| u16::from(part) * u16::from(pixel.a) / 255;
    format!(
        "#{:02x}{:02x}{:02x}",
        over_black(pixel.r),
        over_black(pixel.g),
        over_black(pixel.b)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_not_in_the_list_are_shown_as_written() {
        let text = crate::text::localiser();
        let (keys, index) = key_choices(
            &text,
            "editor-no-key",
            Some("A#"),
            opal_model::Notation::English,
        );
        assert_eq!(keys.last().map(String::as_str), Some("A#"));
        assert_eq!(usize::try_from(index).unwrap(), keys.len() - 1);
        let (_, index) = key_choices(
            &text,
            "editor-no-key",
            Some("G"),
            opal_model::Notation::German,
        );
        assert_eq!(key_at(index).as_deref(), Some("G"));
        assert_eq!(key_at(0), None);
    }

    #[test]
    fn every_message_the_panels_use_exists() {
        let text = crate::text::localiser();
        for source in [include_str!("editor.rs"), include_str!("library.rs")] {
            for (index, _) in source
                .match_indices("\"editor-")
                .chain(source.match_indices("\"library-panel-"))
            {
                let id: String = source[index + 1..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                    .collect();
                // Ids built with format! end in a hyphen; their parts are
                // checked where they are listed.
                if id.ends_with('-') {
                    continue;
                }
                assert!(text.has(&id), "`{id}` is missing from the Fluent files");
            }
        }
        for t in SECTION_TYPES {
            assert!(text.has(&format!("editor-type-{t}")));
        }
        for role in ROLES {
            assert!(text.has(&format!("editor-role-{role}")));
        }
    }

    #[test]
    fn pasted_section_labels_become_headings() {
        let name = |kind: &str| match kind {
            "verse" => "Verse".to_owned(),
            "chorus" => "Chorus".to_owned(),
            "pre-chorus" => "Pre-chorus".to_owned(),
            other => other.to_owned(),
        };
        let pasted =
            "[Verse 1]\nAmazing grace\n\nCHORUS:\nMy chains are gone\n\n(Pre Chorus 2)\nOh";
        let (words, cursor) = pasted_labels(pasted, pasted.len(), &name).unwrap();
        assert_eq!(
            words,
            "Verse 1\nAmazing grace\n\nChorus\nMy chains are gone\n\nPre-chorus 2\nOh"
        );
        assert_eq!(cursor, words.len());
        // Words that only mention a section, chords and headings already
        // written Opal's way are left alone.
        assert_eq!(
            pasted_labels("Verse 1\nThe chorus of angels\n[C]Sing", 3, &name),
            None
        );
    }

    #[test]
    fn a_colour_is_read_from_a_point_of_a_picture() {
        // Two pixels side by side: red, then half see-through white.
        let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &[255, 0, 0, 255, 255, 255, 255, 128],
            2,
            1,
        );
        let picture = slint::Image::from_rgba8(pixels);
        assert_eq!(colour_at(&picture, 0.25, 0.5), "#ff0000");
        // Over the frame's black, as the slide shows it.
        assert_eq!(colour_at(&picture, 0.75, 0.5), "#808080");
        // Beside the picture there is no colour.
        assert_eq!(colour_at(&picture, 1.2, 0.5), "");
        assert_eq!(colour_at(&picture, -0.1, 0.5), "");
    }
}
