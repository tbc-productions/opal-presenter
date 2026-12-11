//! The song editor's Arrangements page: the song's arrangements, and for
//! the one chosen its name, key, languages and order, each section with
//! its words, and the chosen section as the audience sees it.

use opal_model::{LanguageTag, SectionType};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::editor::{Shown, colour_of, key_name, to_i32};
use super::{Operator, strings};
use crate::editing::draft::{Draft, SlidesOf};
use crate::editing::lines;
use crate::editing::sheet::Names;
use crate::{ArrangementEntry, ArrangementModel, OrderRow, SectionChoice};

/// The kinds of new words an arrangement can add, in the menu's order.
const NEW_WORDS: [SectionType; 4] = [
    SectionType::Tag,
    SectionType::Chorus,
    SectionType::Bridge,
    SectionType::Ending,
];

/// What a row of the order shows: the section's place among the song's
/// sections, and whose words are typed in it.
struct RowWords {
    section: usize,
    /// The words typed in the row change these: the arrangement's own,
    /// or the section's (new words, or the default arrangement's).
    of: Option<SlidesOf>,
}

/// Which slides the row at `at` of arrangement `index` shows, and
/// whether its words can be typed there.
fn row_words(draft: &Draft, index: usize, at: usize) -> Option<RowWords> {
    let lyrics = draft.item().body.lyrics()?;
    let id = draft.order(index).get(at)?.clone();
    let section = lyrics.sections.iter().position(|s| s.id == id)?;
    let variation = lyrics.variations.get(index)?;
    let of = if variation.overrides.contains_key(&id) {
        Some(SlidesOf::Override {
            variation: index,
            section: id,
        })
    } else if !draft.order(0).contains(&id)
        || lyrics.sections[section]
            .slides
            .iter()
            .all(|slide| lines::slide_text(slide).trim().is_empty())
    {
        // Words only other arrangements use are theirs to type, as are
        // new words not typed yet; the rest are the song's, typed on the
        // words page.
        Some(SlidesOf::Section(section))
    } else {
        None
    };
    Some(RowWords { section, of })
}

/// A section's first words, short, to tell it apart in a menu.
fn first_words(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let line = line.trim();
    if line.chars().count() > 48 {
        let short: String = line.chars().take(47).collect();
        format!("{}…", short.trim_end())
    } else {
        line.to_owned()
    }
}

impl Operator {
    fn arrangement_model(&self) -> ArrangementModel<'_> {
        self.editor_window.global::<ArrangementModel<'_>>()
    }

    pub(super) fn set_arrangement_texts(&self) {
        let model = self.arrangement_model();
        let t = |id: &str| SharedString::from(self.text.text(id));
        model.set_list_label(t("editor-tab-arrangements"));
        model.set_new_text(t("editor-add-arrangement"));
        model.set_duplicate_text(t("editor-duplicate-arrangement"));
        model.set_more_text(t("editor-more"));
        model.set_make_default_text(t("editor-arrangement-make-default"));
        model.set_move_up_text(t("editor-arrangement-up"));
        model.set_move_down_text(t("editor-arrangement-down"));
        model.set_delete_text(t("editor-remove-arrangement"));
        model.set_default_text(t("editor-arrangement-default"));
        model.set_empty_text(t("editor-arrangements-empty"));
        model.set_name_label(t("editor-arrangement-name"));
        model.set_key_label(t("editor-arrangement-key"));
        model.set_key_down_text(t("editor-arrangement-transpose-down"));
        model.set_key_up_text(t("editor-arrangement-transpose-up"));
        model.set_language_label(t("editor-first-language"));
        model.set_shown_with_label(t("editor-second-language"));
        model.set_order_label(t("editor-arrangement-order"));
        model.set_add_section_text(t("editor-arrangement-add-section"));
        model.set_new_words_heading(t("editor-arrangement-new-words"));
        model.set_own_words_text(t("editor-arrangement-own-words"));
        model.set_song_words_text(t("editor-arrangement-song-words"));
        model.set_type_words(t("editor-arrangement-type-words"));
    }

    pub(super) fn connect_arrangements(&self) {
        let model = self.arrangement_model();
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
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
        on!(on_action, |action| o => o.arrangement_action(&action));
        on!(on_renamed, |name| o => {
            let index = o.editor.borrow().variation;
            let name = name.trim().to_owned();
            if !name.is_empty() {
                o.edit(Shown::Arrangements, |draft| draft.set_variation_name(index, &name));
            }
        });
        on!(on_row_chosen, |row| o => {
            o.arrangement_model().set_row(row);
            o.draw_arrangement_preview();
        });
        on!(on_row_action, |row, action| o => {
            o.arrangement_row_action(usize::try_from(row).unwrap_or(0), &action);
        });
        on!(on_row_edited, |row, text| o => {
            o.arrangement_row_edited(usize::try_from(row).unwrap_or(0), &text);
        });
        on!(on_section_added, |choice| o => {
            let index = o.editor.borrow().variation;
            let id = {
                let view = o.editor.borrow();
                view.draft.as_ref().and_then(|d| {
                    let lyrics = d.item().body.lyrics()?;
                    let choice = usize::try_from(choice).ok()?;
                    Some(lyrics.sections.get(choice)?.id.clone())
                })
            };
            if let Some(id) = id {
                let at = o.insert_at();
                o.edit(Shown::Arrangements, |draft| draft.insert_in_order(index, at, id));
                o.choose_added_row(at);
            }
        });
        on!(on_words_added, |choice| o => {
            let index = o.editor.borrow().variation;
            let Some(kind) = usize::try_from(choice).ok().and_then(|i| NEW_WORDS.get(i)) else {
                return;
            };
            let at = o.insert_at();
            o.edit(Shown::Everything, |draft| {
                draft.add_words_at(index, at, kind.clone());
            });
            o.choose_added_row(at);
        });
    }

    /// The Arrangements page with arrangement `choice` chosen (and, after
    /// a `+`, new words added): a developer option for screenshots.
    pub(super) fn dev_arrangement(&self, choice: &str) {
        let (index, words) = choice.split_once('+').unwrap_or((choice, ""));
        self.editor_model().set_tab(2);
        self.editor.borrow_mut().variation = index.parse().unwrap_or(0);
        self.show_editor(Shown::Arrangements);
        if !words.is_empty() {
            // Once the page is showing, as a click would.
            let weak = self.this.clone();
            slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.arrangement_model().invoke_words_added(0);
                    }
                });
            });
        }
    }

    /// Where a section added from the menu goes: before the row whose
    /// gap was clicked, or at the end.
    fn insert_at(&self) -> usize {
        let model = self.arrangement_model();
        let count = slint::Model::row_count(&model.get_rows());
        usize::try_from(model.get_insert_at()).map_or(count, |at| at.min(count))
    }

    /// The row just added at `at` chosen, and scrolled to when it is the
    /// last.
    fn choose_added_row(&self, at: usize) {
        let model = self.arrangement_model();
        let count = slint::Model::row_count(&model.get_rows());
        let row = at.min(count.saturating_sub(1));
        model.set_row(to_i32(row));
        if row + 1 == count {
            model.set_reveal(model.get_reveal() + 1);
        }
        self.draw_arrangement_preview();
    }

    /// The chosen arrangement's verse order, as pills under its sections,
    /// with what is wrong with it.
    fn show_arrangement_order(&self, variation: usize) {
        let page = self.arrangement_model();
        let (pills, spoken) = self.order_pills(variation);
        page.set_order_pills(ModelRc::new(VecModel::from(pills)));
        page.set_order_spoken(spoken.into());
        let (message, level) = self.order_message_of(variation);
        page.set_order_message(message.into());
        page.set_order_level(level);
    }

    /// One of the list's tools: "new", "duplicate", "default", "up",
    /// "down" or "delete".
    fn arrangement_action(&self, action: &str) {
        let (index, count, name) = {
            let view = self.editor.borrow();
            let lyrics = view.draft.as_ref().and_then(|d| d.item().body.lyrics());
            (
                view.variation,
                lyrics.map_or(0, |l| l.variations.len()),
                lyrics
                    .and_then(|l| l.variations.get(view.variation))
                    .map_or_default(|v| v.name.clone()),
            )
        };
        let mut chosen = Some(index);
        match action {
            "new" => {
                let name = self.text.text("editor-new-arrangement");
                self.edit(Shown::Status, |draft| chosen = draft.add_variation(&name));
            }
            "duplicate" if index < count => {
                let name = self.text.text_with("editor-copy-of", &[("name", &name)]);
                self.edit(Shown::Status, |draft| {
                    chosen = draft.duplicate_variation(index, &name);
                });
            }
            "default" if index > 0 && index < count => {
                self.edit(Shown::Status, |draft| {
                    for at in (1..=index).rev() {
                        draft.move_variation(at, -1);
                    }
                });
                chosen = Some(0);
            }
            "up" if index > 0 && index < count => {
                self.edit(Shown::Status, |draft| draft.move_variation(index, -1));
                chosen = Some(index - 1);
            }
            "down" if index + 1 < count => {
                self.edit(Shown::Status, |draft| draft.move_variation(index, 1));
                chosen = Some(index + 1);
            }
            "delete" if index < count => {
                self.edit(Shown::Status, |draft| draft.remove_variation(index));
                chosen = Some(index.saturating_sub(1));
            }
            _ => return,
        }
        if let Some(chosen) = chosen {
            self.editor.borrow_mut().variation = chosen;
        }
        self.arrangement_model().set_row(0);
        // The words page's typed order is the default arrangement's.
        self.editor.borrow_mut().typed_order = None;
        self.show_editor(Shown::Words);
    }

    /// A row's tool: "up", "down", "remove", "own" or "song".
    fn arrangement_row_action(&self, row: usize, action: &str) {
        let index = self.editor.borrow().variation;
        let id = {
            let view = self.editor.borrow();
            view.draft
                .as_ref()
                .and_then(|d| d.order(index).get(row).cloned())
        };
        let Some(id) = id else { return };
        let model = self.arrangement_model();
        match action {
            "up" if row > 0 => {
                self.edit(Shown::Arrangements, |d| d.move_in_order(index, row, -1));
                model.set_row(to_i32(row - 1));
            }
            "down" => {
                self.edit(Shown::Arrangements, |d| d.move_in_order(index, row, 1));
                let count = slint::Model::row_count(&model.get_rows());
                model.set_row(to_i32((row + 1).min(count.saturating_sub(1))));
            }
            "remove" => {
                self.edit(Shown::Arrangements, |d| d.remove_from_order(index, row));
                model.set_row(to_i32(row.saturating_sub(1)));
            }
            "own" => self.edit(Shown::Arrangements, |d| d.set_override(index, &id, true)),
            "song" => self.edit(Shown::Arrangements, |d| d.set_override(index, &id, false)),
            _ => return,
        }
        self.typed_order_follows(index);
        self.draw_arrangement_preview();
    }

    /// The default arrangement's order changed here: the words page's
    /// typed order shows it afresh.
    fn typed_order_follows(&self, index: usize) {
        if index == 0 {
            self.editor.borrow_mut().typed_order = None;
            self.show_editor(Shown::Words);
        }
    }

    /// Words were typed in row `row`: new words, the default
    /// arrangement's, or this arrangement's own.
    fn arrangement_row_edited(&self, row: usize, text: &str) {
        let index = self.editor.borrow().variation;
        let of = {
            let view = self.editor.borrow();
            view.draft
                .as_ref()
                .and_then(|d| row_words(d, index, row))
                .and_then(|r| r.of)
        };
        let Some(of) = of else { return };
        // What was typed is already showing; the slide follows.
        self.edit_run(
            &format!("arrangement-words-{row}"),
            Shown::Status,
            |draft| {
                draft.set_slides_text(&of, text);
            },
        );
        self.arrangement_preview_soon();
    }

    /// The page, from the draft.
    #[allow(clippy::too_many_lines, reason = "one page, filled in order")]
    pub(super) fn show_arrangements(&self) {
        let text = &self.text;
        let model = self.editor_model();
        let page = self.arrangement_model();
        let yours = self.library_languages();
        {
            let mut view = self.editor.borrow_mut();
            let count = view
                .draft
                .as_ref()
                .and_then(|d| d.item().body.lyrics())
                .map_or(0, |l| l.variations.len());
            if view.variation >= count {
                view.variation = count.saturating_sub(1);
            }
        }
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else { return };
        let Some(lyrics) = draft.item().body.lyrics() else {
            return;
        };
        let notation = super::chords::notation(view.chords.notation);
        let song_key = match &draft.item().body {
            opal_model::Body::Song { core, .. } => core.key.clone(),
            _ => None,
        };
        let default_label = text.text("editor-arrangement-default");
        let entries: Vec<ArrangementEntry> = lyrics
            .variations
            .iter()
            .enumerate()
            .map(|(i, variation)| {
                let order = draft.typed_order(i);
                let key = variation.key.as_ref().or(song_key.as_ref());
                let summary = match key {
                    Some(key) => text.text_with(
                        "editor-arrangement-summary",
                        &[("order", &order), ("key", &key_name(key, notation))],
                    ),
                    None => order,
                };
                ArrangementEntry {
                    name: variation.name.as_str().into(),
                    summary: summary.into(),
                    // Said once: not beside one named Default.
                    is_default: i == 0 && variation.name != default_label,
                }
            })
            .collect();
        page.set_entries(ModelRc::new(VecModel::from(entries)));
        model.set_variation(to_i32(view.variation));
        let Some(variation) = lyrics.variations.get(view.variation) else {
            page.set_rows(ModelRc::default());
            return;
        };
        page.set_name(variation.name.as_str().into());
        let (keys, key_index) =
            super::editor::key_choices(text, "editor-song-key", variation.key.as_deref(), notation);
        model.set_variation_keys(strings(keys));
        model.set_variation_key_index(key_index);

        let tags: Vec<&LanguageTag> = lyrics.translations.keys().collect();
        let mut firsts = vec![text.text("editor-original")];
        let name = |tag: &LanguageTag| super::translations::language_name(tag, &yours);
        firsts.extend(tags.iter().map(|t| name(t)));
        let mut seconds_tags: Vec<&LanguageTag> = lyrics.language.iter().collect();
        seconds_tags.extend(tags.iter().copied());
        let mut seconds = vec![text.text("editor-no-second")];
        seconds.extend(seconds_tags.iter().map(|t| name(t)));
        let position = |list: &[&LanguageTag], tag: &LanguageTag| {
            list.iter()
                .position(|t| t.as_str().eq_ignore_ascii_case(tag.as_str()))
        };
        let first_index = match variation.languages.first() {
            None => 0,
            Some(tag) if lyrics.language.as_ref().is_some_and(|l| l == tag) => 0,
            Some(tag) => position(&tags, tag).map_or(0, |i| to_i32(i + 1)),
        };
        let second_index = variation
            .languages
            .get(1)
            .and_then(|tag| position(&seconds_tags, tag))
            .map_or(0, |i| to_i32(i + 1));
        model.set_first_languages(strings(firsts));
        model.set_first_language_index(first_index);
        model.set_second_languages(strings(seconds));
        model.set_second_language_index(second_index);

        let rows = self.order_rows(draft, view.variation, &view.names);
        let count = rows.len();
        page.set_rows(ModelRc::new(VecModel::from(rows)));
        if usize::try_from(page.get_row()).map_or(true, |row| row >= count) {
            page.set_row(to_i32(count.saturating_sub(1)));
        }

        let sections: Vec<SectionChoice> = lyrics
            .sections
            .iter()
            .enumerate()
            .map(|(i, section)| {
                let name = Draft::heading(section, &view.names);
                let words = first_words(&draft.slides_text(&SlidesOf::Section(i)));
                let title = if words.is_empty() {
                    name.clone()
                } else {
                    text.text_with(
                        "editor-arrangement-section-choice",
                        &[("name", &name), ("words", &words)],
                    )
                };
                SectionChoice {
                    name: name.into(),
                    title: title.into(),
                    colour: colour_of(section.section_type.as_str()),
                }
            })
            .collect();
        page.set_sections(ModelRc::new(VecModel::from(sections)));
        let new_words: Vec<SectionChoice> = NEW_WORDS
            .iter()
            .map(|kind| {
                let name: SharedString = view.names.type_name(kind.as_str()).into();
                SectionChoice {
                    title: name.clone(),
                    name,
                    colour: colour_of(kind.as_str()),
                }
            })
            .collect();
        page.set_new_words(ModelRc::new(VecModel::from(new_words)));
        let variation = view.variation;
        drop(view);
        self.show_arrangement_order(variation);
        self.draw_arrangement_preview();
    }

    /// Each section in arrangement `index`'s order, with its words.
    fn order_rows(&self, draft: &Draft, index: usize, names: &Names) -> Vec<OrderRow> {
        let text = &self.text;
        let Some(lyrics) = draft.item().body.lyrics() else {
            return Vec::new();
        };
        let default_name = lyrics.variations.first().map_or_default(|v| v.name.clone());
        let in_default = draft.order(0);
        let order = draft.order(index);
        (0..order.len())
            .filter_map(|at| {
                let words = row_words(draft, index, at)?;
                let section = lyrics.sections.get(words.section)?;
                let own = matches!(words.of, Some(SlidesOf::Override { .. }));
                let shown = match &words.of {
                    Some(of) => of.clone(),
                    None => SlidesOf::Section(words.section),
                };
                let typed = draft.slides_text(&shown);
                let name = Draft::heading(section, names);
                let chip = if own {
                    text.text("editor-arrangement-own")
                } else if index != 0 && !in_default.contains(&section.id) {
                    text.text_with("editor-arrangement-not-in", &[("name", &default_name)])
                } else {
                    String::new()
                };
                let label_for = |id: &str| text.text_with(id, &[("name", &name)]);
                Some(OrderRow {
                    words: typed.into(),
                    colour: colour_of(section.section_type.as_str()),
                    chip: chip.into(),
                    editable: words.of.is_some() && !draft.is_read_only(),
                    own,
                    words_label: label_for("editor-arrangement-words-of").into(),
                    up_text: label_for("editor-arrangement-move-section-up").into(),
                    down_text: label_for("editor-arrangement-move-section-down").into(),
                    remove_text: label_for("editor-arrangement-remove-section").into(),
                    name: name.into(),
                })
            })
            .collect()
    }

    /// The chosen row's slide drawn once the keys pause, so typing never
    /// waits for it.
    fn arrangement_preview_soon(&self) {
        let timer = self.editor.borrow().arrangement_timer.clone();
        let weak = self.this.clone();
        timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(150),
            move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.draw_arrangement_preview();
                    }
                });
            },
        );
    }

    /// The chosen row's first slide, as this arrangement shows it, and
    /// the line under it.
    pub(super) fn draw_arrangement_preview(&self) {
        let page = self.arrangement_model();
        if self.editor_model().get_tab() != 2 {
            return;
        }
        let row = usize::try_from(page.get_row()).unwrap_or(0);
        let root = self
            .library
            .borrow()
            .info()
            .map(|info| std::path::PathBuf::from(info.root));
        let size = self.slide_picture_size();
        let (picture, caption, label) = {
            let mut view = self.editor.borrow_mut();
            let view = &mut *view;
            let Some(draft) = &view.draft else { return };
            let Some(lyrics) = draft.item().body.lyrics() else {
                return;
            };
            let Some(variation) = lyrics.variations.get(view.variation) else {
                return;
            };
            let order = draft.order(view.variation);
            let slides_in = |at: usize| {
                row_words(draft, view.variation, at).map_or(0, |words| {
                    let of = words.of.unwrap_or(SlidesOf::Section(words.section));
                    draft.slides(&of).map_or(0, Vec::len)
                })
            };
            let total: usize = (0..order.len()).map(slides_in).sum();
            let name = order
                .get(row)
                .and_then(|id| lyrics.section(id))
                .map_or_default(|section| Draft::heading(section, &view.names));
            let caption = self.text.text_with(
                "editor-arrangement-caption",
                &[("name", &name), ("count", &total.to_string())],
            );
            let label = self
                .text
                .text_with("editor-arrangement-preview", &[("name", &name)]);
            let theme = view.theme.as_ref().map(|(item, source)| (item, *source));
            let picture = view.theme_editor.previewer.arrangement_slide(
                draft.item(),
                theme,
                root.as_deref(),
                (&variation.id, row),
                size,
            );
            (picture, caption, label)
        };
        page.set_has_preview(picture.is_some());
        if let Some(picture) = picture {
            page.set_preview(picture);
        }
        page.set_caption(caption.into());
        page.set_preview_label(label.into());
    }
}

#[cfg(test)]
mod tests {
    use super::first_words;

    #[test]
    fn first_words_are_short() {
        assert_eq!(first_words("\nAmazing grace"), "Amazing grace");
        assert_eq!(
            first_words("Through many dangers, toils and snares"),
            "Through many dangers, toils and snares"
        );
    }
}
