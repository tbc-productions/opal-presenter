//! The song editor's Translations page: the song's languages, and for the
//! one chosen the original and the translation side by side, slide by
//! slide, with the slide the keyboard is in as the audience sees it.
//! Languages are added from Opal's list or as languages of the library's
//! own, which the library keeps (`library.add_language`).

use std::rc::Rc;

use opal_api::{AddLanguage, LanguageInfo};
use opal_model::{LanguageTag, Line};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::editor::{Shown, colour_of, to_i32};
use super::{Operator, spawn, strings};
use crate::editing::draft::Draft;
use crate::editing::lines;
use crate::editing::sheet::Names;
use crate::{LanguagePill, TranslationModel, TranslationRow};

/// The languages a translation can be added in: each one's code and its
/// name in the language itself, which needs no translating.
pub(super) const LANGUAGES: &[(&str, &str)] = &[
    ("af", "Afrikaans"),
    ("ar", "العربية"),
    ("bg", "Български"),
    ("bn", "বাংলা"),
    ("cs", "Čeština"),
    ("cy", "Cymraeg"),
    ("da", "Dansk"),
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("en", "English"),
    ("es", "Español"),
    ("et", "Eesti"),
    ("fa", "فارسی"),
    ("fi", "Suomi"),
    ("fil", "Filipino"),
    ("fj", "Vosa Vakaviti"),
    ("fr", "Français"),
    ("he", "עברית"),
    ("hi", "हिन्दी"),
    ("hr", "Hrvatski"),
    ("hu", "Magyar"),
    ("id", "Bahasa Indonesia"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("km", "ខ្មែរ"),
    ("ko", "한국어"),
    ("lt", "Lietuvių"),
    ("lv", "Latviešu"),
    ("mi", "Te Reo Māori"),
    ("ms", "Bahasa Melayu"),
    ("my", "မြန်မာ"),
    ("nb", "Norsk bokmål"),
    ("ne", "नेपाली"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("pt", "Português"),
    ("pt-BR", "Português (Brasil)"),
    ("ro", "Română"),
    ("ru", "Русский"),
    ("sk", "Slovenčina"),
    ("sl", "Slovenščina"),
    ("sm", "Gagana Sāmoa"),
    ("sr", "Српски"),
    ("sv", "Svenska"),
    ("sw", "Kiswahili"),
    ("ta", "தமிழ்"),
    ("te", "తెలుగు"),
    ("th", "ไทย"),
    ("to", "Lea Faka-Tonga"),
    ("tpi", "Tok Pisin"),
    ("tr", "Türkçe"),
    ("uk", "Українська"),
    ("ur", "اردو"),
    ("vi", "Tiếng Việt"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
];

/// The page's own state.
#[derive(Default)]
pub struct TranslationView {
    /// The slide the keyboard was last in: its section's place among the
    /// song's sections, and the slide.
    at: Option<(usize, usize)>,
    /// The slide is shown with the translation alone, not under the
    /// original.
    alone: bool,
    /// Draws the slide once typing pauses.
    timer: Rc<slint::Timer>,
    /// The picker moves the translation to another language rather than
    /// adding one.
    changing: bool,
    /// The picker's languages as listed, by tag: the library's own, and
    /// the rest.
    yours: Vec<LanguageTag>,
    all: Vec<LanguageTag>,
}

impl TranslationView {
    /// As a newly opened item has it.
    pub(super) fn reset(&mut self) {
        self.at = None;
    }
}

/// A language's name: its own for a language Opal lists, the library's
/// for one of its own, or else its tag.
pub(super) fn language_name(tag: &LanguageTag, yours: &[LanguageInfo]) -> String {
    LANGUAGES
        .iter()
        .find(|(code, _)| code.eq_ignore_ascii_case(tag.as_str()))
        .map(|(_, name)| (*name).to_owned())
        .or_else(|| {
            yours
                .iter()
                .find(|l| l.tag.eq_ignore_ascii_case(tag.as_str()))
                .map(|l| l.name.clone())
        })
        .unwrap_or_else(|| tag.as_str().to_owned())
}

/// The tag for a language of the library's own called `name`, checked
/// for spelling as `spell` (`und` for none), such as `en-x-kriol`: up to
/// three words of the name, each cut to eight letters, and a number after
/// them when `taken` has it already.
fn custom_tag(name: &str, spell: &str, taken: &[LanguageTag]) -> LanguageTag {
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(3)
        .map(|word| {
            word.chars()
                .take(8)
                .collect::<String>()
                .to_ascii_lowercase()
        })
        .collect();
    let base = if words.is_empty() {
        format!("{spell}-x-language")
    } else {
        format!("{spell}-x-{}", words.join("-"))
    };
    let free = |tag: &str| !taken.iter().any(|t| t.as_str().eq_ignore_ascii_case(tag));
    if free(&base) {
        return LanguageTag::new(&base);
    }
    // One more than there are tags is always free.
    (2..=taken.len() + 2)
        .map(|n| format!("{base}-{n}"))
        .find(|tag| free(tag))
        .map_or_else(|| LanguageTag::new(&base), |tag| LanguageTag::new(&tag))
}

/// Whether `query` (lower case) finds a language by its name or tag.
fn finds(query: &str, name: &str, tag: &str) -> bool {
    query.is_empty()
        || name.to_lowercase().contains(query)
        || tag.to_ascii_lowercase().starts_with(query)
}

/// A slide's words without chords, as the original column shows them.
fn plain(slide: &[Line]) -> String {
    slide
        .iter()
        .map(Line::plain_text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The page's lines for the translation into `language`: each section's
/// heading, then its slides; and how many slides have words in the
/// translation, of how many.
fn rows_for(
    draft: &Draft,
    language: &LanguageTag,
    language_name: &str,
    names: &Names,
    text: &opal_i18n::Localiser,
) -> (Vec<TranslationRow>, usize, usize) {
    let mut rows = Vec::new();
    let (mut done, mut total) = (0, 0);
    let Some(lyrics) = draft.item().body.lyrics() else {
        return (rows, 0, 0);
    };
    let translation = lyrics.translations.get(language);
    for (index, section) in lyrics.sections.iter().enumerate() {
        let theirs = translation.and_then(|t| t.get(&section.id));
        let count = section
            .slides
            .len()
            .max(theirs.map_or(0, |t| t.slides.len()))
            .max(1);
        let name = Draft::heading(section, names);
        let texts: Vec<String> = (0..count)
            .map(|slide| {
                theirs
                    .and_then(|t| t.slides.get(slide))
                    .map_or_default(|s| lines::slide_text(s))
            })
            .collect();
        let filled = texts.iter().filter(|t| !t.trim().is_empty()).count();
        done += filled;
        total += count;
        let (state, state_kind) = if filled == count {
            (text.text("editor-translation-done"), 2)
        } else if filled == 0 {
            (text.text("editor-translation-none"), 0)
        } else {
            (
                text.text_with(
                    "editor-translation-some",
                    &[("done", &filled.to_string()), ("count", &count.to_string())],
                ),
                1,
            )
        };
        let colour = colour_of(section.section_type.as_str());
        rows.push(TranslationRow {
            heading: true,
            name: name.as_str().into(),
            state: state.into(),
            state_kind,
            colour,
            section: to_i32(index),
            slide: -1,
            ..TranslationRow::default()
        });
        for (slide, words) in texts.into_iter().enumerate() {
            let label = text.text_with(
                "editor-translation-slide-label",
                &[
                    ("language", language_name),
                    ("section", &name),
                    ("slide", &(slide + 1).to_string()),
                ],
            );
            rows.push(TranslationRow {
                heading: false,
                colour,
                original: section
                    .slides
                    .get(slide)
                    .map_or_default(|s| plain(s))
                    .into(),
                text: words.into(),
                label: label.into(),
                section: to_i32(index),
                slide: to_i32(slide),
                ..TranslationRow::default()
            });
        }
    }
    (rows, done, total)
}

impl Operator {
    fn translation_model(&self) -> TranslationModel<'_> {
        self.editor_window.global::<TranslationModel<'_>>()
    }

    /// The library's own languages.
    pub(super) fn library_languages(&self) -> Vec<LanguageInfo> {
        self.library
            .borrow()
            .info()
            .map_or_default(|info| info.languages)
    }

    pub(super) fn set_translation_texts(&self) {
        let model = self.translation_model();
        let t = |id: &str| SharedString::from(self.text.text(id));
        model.set_list_label(t("editor-tab-translations"));
        model.set_add_text(t("editor-add-language"));
        model.set_search_label(t("editor-search-languages"));
        model.set_yours_heading(t("editor-your-languages"));
        model.set_custom_text(t("editor-custom-language"));
        model.set_custom_title(t("editor-custom-language-title"));
        model.set_custom_name_label(t("editor-custom-language-name"));
        model.set_custom_spell_label(t("editor-custom-language-spelling"));
        model.set_cancel_text(t("editor-cancel"));
        model.set_custom_add_text(t("editor-custom-language-add"));
        model.set_change_title(t("editor-change-language-title"));
        model.set_more_text(t("editor-more"));
        model.set_change_text(t("editor-change-language"));
        model.set_empty_text(t("editor-translations-empty"));
        model.set_show_label(t("editor-translation-show"));
        model.set_show_choices(strings(vec![
            self.text.text("editor-translation-with-original"),
            self.text.text("editor-translation-alone"),
        ]));
        let mut spellings = vec![self.text.text("editor-custom-language-no-spelling")];
        spellings.extend(LANGUAGES.iter().map(|(_, name)| (*name).to_owned()));
        model.set_spell_choices(strings(spellings));
    }

    pub(super) fn connect_translations(&self) {
        let model = self.translation_model();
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
        on!(on_chosen, |index| o => {
            o.editor.borrow_mut().translation = usize::try_from(index).unwrap_or(0);
            o.show_translations();
        });
        on!(on_picker, |at, changing| o => o.open_language_picker(at, changing));
        on!(on_searched, |query| o => o.list_languages(&query));
        on!(on_picked, |yours, index| o => o.language_picked(yours, index));
        on!(on_custom_added, |name, spell| o => o.add_custom_language(&name, spell));
        on!(on_delete, | | o => {
            if let Some(language) = o.translation_language() {
                o.edit(Shown::Status, |draft| draft.remove_translation(&language));
                o.show_translations();
                o.show_arrangements();
            }
        });
        on!(on_slide_edited, |section, slide, text| o => {
            o.translated_slide_edited(section, slide, &text);
        });
        on!(on_slide_focused, |row| o => {
            let at = {
                let rows = o.translation_model().get_rows();
                rows.row_data(usize::try_from(row).unwrap_or(0))
                    .filter(|r| !r.heading)
                    .and_then(|r| Some((usize::try_from(r.section).ok()?, usize::try_from(r.slide).ok()?)))
            };
            if let Some(at) = at {
                o.editor.borrow_mut().translations.at = Some(at);
                o.translation_model().set_current(row);
                o.draw_translation_preview();
            }
        });
        on!(on_shown, |alone| o => {
            o.editor.borrow_mut().translations.alone = alone;
            o.translation_model().set_alone(alone);
            o.draw_translation_preview();
        });
    }

    /// The Translations page with translation `choice` chosen (and, after
    /// a `+`, the picker open: `add`, or `custom` for a language of the
    /// library's own): a developer option for screenshots.
    pub(super) fn dev_translation(&self, choice: &str) {
        let (index, open) = choice.split_once('+').unwrap_or((choice, ""));
        self.editor_model().set_tab(3);
        self.editor.borrow_mut().translation = index.parse().unwrap_or(0);
        self.show_editor(Shown::Translations);
        if !open.is_empty() {
            let custom = open == "custom";
            let weak = self.this.clone();
            slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        let model = operator.translation_model();
                        operator
                            .open_language_picker(slint::LogicalPosition::new(300.0, 190.0), false);
                        model.set_custom_form(custom);
                    }
                });
            });
        }
    }

    /// A library language was added or renamed.
    pub(super) fn languages_changed(&self) {
        if self.editor.borrow().draft.is_some() {
            self.show_translations();
        }
    }

    /// The page, from the draft.
    pub(super) fn show_translations(&self) {
        let page = self.translation_model();
        let yours = self.library_languages();
        {
            let mut view = self.editor.borrow_mut();
            let count = view
                .draft
                .as_ref()
                .and_then(|d| d.item().body.lyrics())
                .map_or(0, |l| l.translations.len());
            if view.translation >= count {
                view.translation = count.saturating_sub(1);
            }
        }
        let language = self.translation_language();
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else { return };
        let Some(lyrics) = draft.item().body.lyrics() else {
            return;
        };
        let pills: Vec<LanguagePill> = lyrics
            .translations
            .keys()
            .map(|tag| {
                let name = language_name(tag, &yours);
                let (_, done, total) = rows_for(draft, tag, &name, &view.names, &self.text);
                LanguagePill {
                    name: name.into(),
                    count: self
                        .text
                        .text_with(
                            "editor-translation-count",
                            &[("done", &done.to_string()), ("count", &total.to_string())],
                        )
                        .into(),
                }
            })
            .collect();
        page.set_languages(ModelRc::new(VecModel::from(pills)));
        page.set_language(to_i32(view.translation));
        page.set_original_name(
            lyrics
                .language
                .as_ref()
                .map_or_else(
                    || self.text.text("editor-original-words"),
                    |tag| language_name(tag, &yours),
                )
                .into(),
        );
        page.set_alone(view.translations.alone);
        let Some(language) = language else {
            page.set_rows(ModelRc::default());
            page.set_language_name(SharedString::new());
            return;
        };
        let name = language_name(&language, &yours);
        page.set_language_name(name.as_str().into());
        page.set_delete_text(
            self.text
                .text_with("editor-delete-translation", &[("language", &name)])
                .into(),
        );
        page.set_not_yet_text(
            self.text
                .text_with("editor-translation-not-yet", &[("language", &name)])
                .into(),
        );
        let (rows, _, _) = rows_for(draft, &language, &name, &view.names, &self.text);
        let at = view.translations.at.unwrap_or((0, 0));
        let current = rows
            .iter()
            .position(|r| !r.heading && r.section == to_i32(at.0) && r.slide == to_i32(at.1))
            .or_else(|| rows.iter().position(|r| !r.heading));
        page.set_current(current.map_or(-1, to_i32));
        page.set_rows(ModelRc::new(VecModel::from(rows)));
        drop(view);
        self.translation_preview_soon();
    }

    /// While a slide is typed, the counts follow; its words, already on
    /// screen, are left alone.
    fn show_translation_counts(&self) {
        let page = self.translation_model();
        let yours = self.library_languages();
        let Some(language) = self.translation_language() else {
            return;
        };
        let view = self.editor.borrow();
        let Some(draft) = &view.draft else { return };
        let name = language_name(&language, &yours);
        let (rows, done, total) = rows_for(draft, &language, &name, &view.names, &self.text);
        let shown = page.get_rows();
        for (i, row) in rows.into_iter().enumerate() {
            if row.heading && shown.row_data(i).is_some_and(|old| old.state != row.state) {
                shown.set_row_data(i, row);
            }
        }
        let pills = page.get_languages();
        if let Some(mut pill) = pills.row_data(view.translation) {
            pill.count = self
                .text
                .text_with(
                    "editor-translation-count",
                    &[("done", &done.to_string()), ("count", &total.to_string())],
                )
                .into();
            pills.set_row_data(view.translation, pill);
        }
    }

    fn translated_slide_edited(&self, section: i32, slide: i32, text: &str) {
        let Some(language) = self.translation_language() else {
            return;
        };
        let (Ok(section), Ok(slide)) = (usize::try_from(section), usize::try_from(slide)) else {
            return;
        };
        let id = self
            .editor
            .borrow()
            .draft
            .as_ref()
            .and_then(|d| Some(d.item().body.lyrics()?.sections.get(section)?.id.clone()));
        let Some(id) = id else { return };
        self.editor.borrow_mut().translations.at = Some((section, slide));
        self.edit_run(
            &format!("translation-{section}-{slide}"),
            Shown::Status,
            |draft| draft.set_translated_slide(&language, &id, slide, text),
        );
        self.show_translation_counts();
        self.translation_preview_soon();
    }

    // Choosing a language ------------------------------------------------------

    fn open_language_picker(&self, at: slint::LogicalPosition, changing: bool) {
        let page = self.translation_model();
        self.editor.borrow_mut().translations.changing = changing;
        page.set_changing(changing);
        page.set_custom_form(false);
        page.set_picker_at(at);
        self.list_languages("");
        page.set_picker_open(true);
    }

    /// The languages the song has no translation into that match `query`:
    /// the library's own, then the rest.
    fn list_languages(&self, query: &str) {
        let page = self.translation_model();
        let yours = self.library_languages();
        let query = query.trim().to_lowercase();
        let has: Vec<LanguageTag> = {
            let view = self.editor.borrow();
            view.draft
                .as_ref()
                .and_then(|d| d.item().body.lyrics())
                .map_or_default(|l| {
                    l.translations
                        .keys()
                        .cloned()
                        .chain(l.language.clone())
                        .collect()
                })
        };
        let free = |tag: &str| !has.iter().any(|t| t.as_str().eq_ignore_ascii_case(tag));
        let (mut your_tags, mut your_names) = (Vec::new(), Vec::new());
        for language in &yours {
            if free(&language.tag) && finds(&query, &language.name, &language.tag) {
                your_tags.push(LanguageTag::new(&language.tag));
                your_names.push(language.name.clone());
            }
        }
        let (mut all_tags, mut all_names) = (Vec::new(), Vec::new());
        for (code, name) in LANGUAGES {
            if free(code) && finds(&query, name, code) {
                all_tags.push(LanguageTag::new(*code));
                all_names.push((*name).to_owned());
            }
        }
        page.set_yours(strings(your_names));
        page.set_all(strings(all_names));
        page.set_no_match(
            self.text
                .text_with("editor-no-languages-match", &[("query", query.as_str())])
                .into(),
        );
        let mut view = self.editor.borrow_mut();
        view.translations.yours = your_tags;
        view.translations.all = all_tags;
    }

    fn language_picked(&self, yours: bool, index: i32) {
        let tag = {
            let view = self.editor.borrow();
            let list = if yours {
                &view.translations.yours
            } else {
                &view.translations.all
            };
            usize::try_from(index)
                .ok()
                .and_then(|i| list.get(i).cloned())
        };
        if let Some(tag) = tag {
            self.use_language(&tag);
        }
    }

    /// Adds the translation into `tag`, or moves the chosen one to it.
    fn use_language(&self, tag: &LanguageTag) {
        let changing = self.editor.borrow().translations.changing;
        let from = self.translation_language();
        let result = self.editor_try(|draft| match (&from, changing) {
            (Some(from), true) => draft.change_translation_language(from, tag),
            _ => draft.add_translation(tag.as_str()),
        });
        if result.is_ok() {
            let position = self.editor.borrow().draft.as_ref().and_then(|d| {
                d.item()
                    .body
                    .lyrics()?
                    .translations
                    .keys()
                    .position(|t| t.matches(tag))
            });
            self.editor.borrow_mut().translation = position.unwrap_or(0);
            self.translation_model().set_picker_open(false);
        }
        self.name_result(result, Shown::Translations);
        self.show_arrangements();
    }

    /// Adds a language of the library's own, then the translation into it.
    fn add_custom_language(&self, name: &str, spell: i32) {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return;
        }
        let yours = self.library_languages();
        // The same name again is the language the library has.
        if let Some(existing) = yours
            .iter()
            .find(|l| l.name.to_lowercase() == name.to_lowercase())
        {
            self.use_language(&LanguageTag::new(&existing.tag));
            return;
        }
        let spell = usize::try_from(spell)
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| LANGUAGES.get(i))
            .map_or("und", |(code, _)| *code);
        let taken: Vec<LanguageTag> = yours.iter().map(|l| LanguageTag::new(&l.tag)).collect();
        let tag = custom_tag(&name, spell, &taken);
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let command = AddLanguage {
                tag: tag.as_str().to_owned(),
                name,
            };
            match core.dispatch(command).await {
                Ok(_) => operator.use_language(&tag),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    // The slide ------------------------------------------------------------------

    fn translation_preview_soon(&self) {
        let timer = self.editor.borrow().translations.timer.clone();
        let weak = self.this.clone();
        timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(150),
            move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.draw_translation_preview();
                    }
                });
            },
        );
    }

    /// The slide the keyboard was last in, as the audience sees it, and
    /// the line under it.
    fn draw_translation_preview(&self) {
        let page = self.translation_model();
        if self.editor_model().get_tab() != 3 {
            return;
        }
        let Some(language) = self.translation_language() else {
            return;
        };
        let yours = self.library_languages();
        let root = self
            .library
            .borrow()
            .info()
            .map(|info| std::path::PathBuf::from(info.root));
        let size = self.slide_picture_size();
        let (picture, caption, label, empty) = {
            let mut view = self.editor.borrow_mut();
            let view = &mut *view;
            let Some(draft) = &view.draft else { return };
            let Some(lyrics) = draft.item().body.lyrics() else {
                return;
            };
            let (section, slide) = view.translations.at.unwrap_or((0, 0));
            let Some(heading) = lyrics.sections.get(section) else {
                return;
            };
            let name = Draft::heading(heading, &view.names);
            let caption = self.text.text_with(
                "editor-translation-caption",
                &[("section", &name), ("slide", &(slide + 1).to_string())],
            );
            let label = self.text.text_with(
                "editor-translation-preview",
                &[
                    ("section", &name),
                    ("slide", &(slide + 1).to_string()),
                    ("language", &language_name(&language, &yours)),
                ],
            );
            let empty = lyrics
                .translations
                .get(&language)
                .and_then(|t| t.get(&heading.id))
                .and_then(|t| t.slides.get(slide))
                .is_none_or(|s| lines::slide_text(s).trim().is_empty());
            let theme = view.theme.as_ref().map(|(item, source)| (item, *source));
            let picture = view.theme_editor.previewer.translation_slide(
                draft.item(),
                theme,
                root.as_deref(),
                (section, slide),
                (&language, !view.translations.alone),
                size,
            );
            (picture, caption, label, empty)
        };
        page.set_has_preview(picture.is_some());
        if let Some(picture) = picture {
            page.set_preview(picture);
        }
        page.set_current_empty(empty);
        page.set_caption(caption.into());
        page.set_preview_label(label.into());
    }
}

#[cfg(test)]
mod tests {
    use opal_model::LanguageTag;

    use super::{custom_tag, finds};

    #[test]
    fn custom_tags_are_private_and_unique() {
        let tag = custom_tag("Kimberley Kriol", "en", &[]);
        assert_eq!(tag.as_str(), "en-x-kimberle-kriol");
        assert!(tag.is_valid() && tag.is_private());
        let taken = [LanguageTag::new("und-x-kriol")];
        assert_eq!(custom_tag("Kriol", "und", &taken).as_str(), "und-x-kriol-2");
        // A name with no letters Opal can put in a tag still gets one.
        let tag = custom_tag("ꓓꓳꓽ", "und", &[]);
        assert_eq!(tag.as_str(), "und-x-language");
        assert!(tag.is_valid());
        assert!(custom_tag("Kriol", "zh-Hant", &[]).is_valid());
    }

    #[test]
    fn languages_are_found_by_name_or_tag() {
        assert!(finds("deu", "Deutsch", "de"));
        assert!(finds("de", "Deutsch", "de"));
        assert!(finds("", "Deutsch", "de"));
        assert!(!finds("fr", "Deutsch", "de"));
    }
}
