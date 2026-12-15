//! The Bible panel: choosing a translation and a passage, seeing its verses
//! as they are found, and showing it live. Everything goes through the
//! `bible.*` queries and `live.show_passage`.

use opal_api::{
    BibleFileInfo, BibleSummary, GetPassage, ImportBible, InspectBibleFiles, ListBibles,
    ShowPassage,
};
use std::fmt::Write as _;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::{Operator, spawn, strings};
use crate::{BibleDetailsModel, BibleModel, BibleNameModel, BibleVerse, BundledBible};

/// The layout styles' names, in `VerseLayout::ALL`'s order.
pub(super) const LAYOUT_NAMES: [&str; 4] = [
    "bible-layout-verse-per-slide",
    "bible-layout-verse-per-line",
    "bible-layout-continuous",
    "bible-layout-continuous-whole-verses",
];

/// The place of `layout` in the layout styles offered.
pub(super) fn layout_index(layout: opal_api::VerseLayout) -> i32 {
    opal_api::VerseLayout::ALL
        .iter()
        .position(|l| *l == layout)
        .and_then(|i| i32::try_from(i).ok())
        .unwrap_or(0)
}

/// The layout style at `index` in the choices offered.
pub(super) fn layout_at(index: i32) -> Option<opal_api::VerseLayout> {
    usize::try_from(index)
        .ok()
        .and_then(|i| opal_api::VerseLayout::ALL.get(i))
        .copied()
}

/// The panel's own state.
#[derive(Default)]
pub(super) struct BibleView {
    pub(super) bibles: Vec<BibleSummary>,
    /// The chosen Bible's id.
    bible: Option<String>,
    /// The Bible whose details are open.
    details_for: Option<String>,
    /// The languages its details offer, as tags, in their list's order.
    details_languages: Vec<String>,
    /// The Bibles remembered from last time have been chosen.
    restored: bool,
    /// Increases with every lookup, so a slow answer to an older one is
    /// ignored.
    lookups: u64,
    /// Every name the chosen Bible's books can be typed as, in order.
    book_names: Vec<String>,
    /// The operator has asked for the passage typed (Return), so a problem
    /// with it is shown; until then, typing shows none.
    attempted: bool,
    /// What is wrong with the reference as typed, kept until it is asked
    /// for, and how serious it is.
    problem: Option<(String, crate::InfoSeverity)>,
    /// The verses in the table: a passage's, or those found by their
    /// words.
    rows: Vec<opal_api::PassageVerseText>,
    /// The rows chosen; none means all of them.
    chosen: std::collections::BTreeSet<usize>,
    /// Where a Shift range starts, and where it reaches.
    anchor: Option<usize>,
    reach: Option<usize>,
    /// Increases with every change Preview follows, so only the last of a
    /// quick run of them fills it.
    previews: u64,
}

/// The words of Jesus in the verse table, light and dark: red, at 4.5:1 or
/// more on the panel.
const JESUS_LIGHT: &str = "#B3261E";
const JESUS_DARK: &str = "#FF8F85";
/// Footnote letters in the verse table: the accent colour.
const NOTE_LIGHT: &str = "#005FB8";
const NOTE_DARK: &str = "#60CDFF";

/// Letters for footnote callers: a, b, c … then aa, ab …. Plain
/// letters, as the list's text can't be raised and the interface fonts
/// have no raised letters; the note colour sets them apart.
pub(super) fn caller(index: usize) -> String {
    let mut letters = Vec::new();
    let mut n = index;
    loop {
        letters.push(char::from(b'a' + u8::try_from(n % 26).unwrap_or(0)));
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    letters.iter().rev().collect()
}

/// `text` with every ASCII punctuation mark escaped, so markdown keeps it
/// as written.
pub(super) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A verse's words as markdown: the words of Jesus in `jesus`, each
/// footnote's raised letter (numbered from `first_note`) in `note`.
pub(super) fn verse_markdown(
    verse: &opal_api::PassageVerseText,
    first_note: usize,
    jesus: &str,
    note: &str,
) -> String {
    let text = &verse.text;
    let byte = |chars: usize| {
        text.char_indices()
            .nth(chars)
            .map_or(text.len(), |(at, _)| at)
    };
    // Where something starts or ends: (byte, order, what).
    let mut cuts: Vec<(usize, u8, Option<usize>)> = Vec::new();
    for (start, end) in &verse.wj {
        cuts.push((byte(*start), 1, None));
        cuts.push((byte(*end), 0, None));
    }
    for (n, (at, _)) in verse.notes.iter().enumerate() {
        cuts.push((byte(*at), 2, Some(n)));
    }
    cuts.sort_unstable();
    let mut out = String::new();
    let mut at = 0;
    let mut red = false;
    for (cut, kind, n) in cuts {
        let cut = cut.clamp(at, text.len());
        out.push_str(&escape(&text[at..cut]));
        at = cut;
        match (kind, n) {
            (0, _) if red => {
                out.push_str("</font>");
                red = false;
            }
            (1, _) if !red => {
                let _ = write!(out, "<font color=\"{jesus}\">");
                red = true;
            }
            (2, Some(n)) => {
                if red {
                    out.push_str("</font>");
                }
                let _ = write!(
                    out,
                    "<font color=\"{note}\">{}</font>",
                    caller(first_note + n)
                );
                if red {
                    let _ = write!(out, "<font color=\"{jesus}\">");
                }
            }
            _ => {}
        }
    }
    out.push_str(&escape(&text[at..]));
    if red {
        out.push_str("</font>");
    }
    out
}

/// The table's rows for a passage's verses, numbered with their chapter
/// when the passage crosses `chapters`.
fn table_rows(verses: &[opal_api::PassageVerseText], chapters: bool) -> Vec<BibleVerse> {
    let mut notes = 0;
    verses
        .iter()
        .map(|v| {
            let light = verse_markdown(v, notes, JESUS_LIGHT, NOTE_LIGHT);
            let dark = verse_markdown(v, notes, JESUS_DARK, NOTE_DARK);
            notes += v.notes.len();
            BibleVerse {
                number: if chapters {
                    format!("{}:{}", v.chapter, v.verse)
                } else {
                    v.verse.to_string()
                }
                .into(),
                text: v.text.as_str().into(),
                styled: styled(&light, &v.text),
                styled_dark: styled(&dark, &v.text),
                heading: v.headings.join("\n").into(),
                selected: false,
            }
        })
        .collect()
}

/// The verse's words, styled from `markdown`, or plain when that can't be
/// read.
fn styled(markdown: &str, plain: &str) -> slint::StyledText {
    slint::StyledText::from_markdown(markdown)
        .unwrap_or_else(|_| slint::StyledText::from_plain_text(plain))
}

/// A reference for the chosen rows of `rows`, by book id: rows next to each
/// other in one chapter make a range (`Mark 12:28, 30-31; Mark 13:1`).
pub(super) fn chosen_reference(
    rows: &[opal_api::PassageVerseText],
    chosen: &std::collections::BTreeSet<usize>,
) -> Option<String> {
    /// Verses one after another: a book, and the first and last chapter
    /// and verse.
    struct Run<'a> {
        book: &'a str,
        start: (u16, u16),
        end: (u16, u16),
        at: usize,
    }
    let mut runs: Vec<Run<'_>> = Vec::new();
    for &at in chosen {
        let row = rows.get(at)?;
        // The next row of the table, and the next verse: the next in its
        // chapter, or the first of the next chapter.
        let follows = runs.last().is_some_and(|run| {
            run.at + 1 == at
                && run.book == row.book
                && ((row.chapter == run.end.0 && row.verse == run.end.1 + 1)
                    || (row.chapter == run.end.0 + 1 && row.verse == 1))
        });
        match runs.last_mut() {
            Some(run) if follows => {
                run.end = (row.chapter, row.verse);
                run.at = at;
            }
            _ => runs.push(Run {
                book: &row.book,
                start: (row.chapter, row.verse),
                end: (row.chapter, row.verse),
                at,
            }),
        }
    }
    let mut out = String::new();
    let mut last: Option<(&str, u16)> = None;
    for run in &runs {
        let (chapter, verse) = run.start;
        // Within the chapter the last run ended in, only the verses.
        if last == Some((run.book, chapter)) {
            let _ = write!(out, ", {verse}");
        } else {
            if !out.is_empty() {
                out.push_str("; ");
            }
            let _ = write!(out, "{} {chapter}:{verse}", run.book);
        }
        if run.end != run.start {
            if run.end.0 == chapter {
                let _ = write!(out, "-{}", run.end.1);
            } else {
                let _ = write!(out, "-{}:{}", run.end.0, run.end.1);
            }
        }
        last = Some((run.book, run.end.0));
    }
    (!out.is_empty()).then_some(out)
}

/// A reference for every row of `rows`.
pub(super) fn every_reference(rows: &[opal_api::PassageVerseText]) -> String {
    chosen_reference(rows, &(0..rows.len()).collect()).unwrap_or_default()
}

/// Whether `reference` names a chapter as well as a book: a number after
/// the book's name ("John 3", not "John" or "1 John").
pub(super) fn names_a_chapter(reference: &str) -> bool {
    let rest = reference
        .trim_start()
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start();
    rest.chars().any(|c| c.is_ascii_digit())
}

/// Folds a name for matching what is typed: lower case, letters and
/// numbers only.
fn fold(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// How long typing pauses before the words typed are searched for.
const SEARCH_PAUSE: std::time::Duration = std::time::Duration::from_millis(180);

/// The book names `typed` could be the start of, while a book is still
/// being typed (a number before the name, as in "1 Cor", is part of it;
/// a number after it is the chapter). At most six, each once.
pub(super) fn book_suggestions(names: &[String], typed: &str) -> Vec<String> {
    let typed = typed.trim_start();
    let rest = typed
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start();
    if rest.is_empty() || rest.chars().any(|c| c.is_ascii_digit()) {
        return Vec::new();
    }
    let folded = fold(typed);
    let mut found: Vec<String> = Vec::new();
    for name in names {
        let name_folded = fold(name);
        if name_folded.starts_with(&folded)
            && name_folded != folded
            && !found.iter().any(|f| fold(f) == name_folded)
        {
            found.push(name.clone());
        }
        if found.len() == 6 {
            break;
        }
    }
    found
}

impl BibleView {
    /// The Bible chosen in the panel: the default.
    pub(super) fn chosen_bible(&self) -> Option<String> {
        self.bible.clone()
    }
}

impl Operator {
    /// Chooses the Bible `id` in the panel, which makes it the default
    /// (`settings.set_bible_choice`).
    pub(super) fn choose_bible(&self, id: &str) {
        let index = self
            .bible
            .borrow()
            .bibles
            .iter()
            .position(|bible| bible.id == id)
            .and_then(|i| i32::try_from(i).ok());
        if let Some(index) = index {
            self.window
                .global::<BibleModel<'_>>()
                .set_bible_index(index);
            self.bible_chosen(index);
        }
    }

    pub(super) fn set_bible_texts(&self) {
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        let model = self.window.global::<BibleModel<'_>>();
        model.set_bible_label(t("bible-panel-bible"));
        model.set_reference_label(t("bible-panel-reference"));
        model.set_reference_hint(t("bible-panel-reference-hint"));
        model.set_layout_label(t("bible-layout"));
        model.set_second_label(t("bible-panel-second"));
        model.set_show_text(t("bible-panel-show"));
        model.set_add_text(t("bible-panel-add"));
        model.set_import_text(t("bible-panel-import"));
        model.set_get_text(t("bible-panel-get"));
        model.set_add_bundled_text(t("bible-panel-add-bundled"));
        model.set_empty_text(t("bible-panel-empty"));
        model.set_bundled_heading(t("bible-panel-bundled-heading"));
        self.show_bundled_bibles(None);
        model.set_verses_label(t("bible-panel-verses"));
        model.set_verse_column(t("bible-panel-verse-column"));
        model.set_text_column(t("bible-panel-text-column"));
        model.set_none_text(t("bible-panel-none"));
        {
            let text = self.text.clone();
            model.on_count_text(move |count| {
                opal_crash::guard(|| {
                    text.text_with("bible-panel-count", &[("count", &count.to_string())])
                        .into()
                })
            });
        }
        {
            let text = self.text.clone();
            model.on_chosen_count_text(move |chosen, count| {
                opal_crash::guard(|| {
                    text.text_with(
                        "bible-panel-chosen-count",
                        &[
                            ("chosen", &chosen.to_string()),
                            ("count", &count.to_string()),
                        ],
                    )
                    .into()
                })
            });
        }
        model.set_details_text(t("bible-panel-details"));
        model.set_select_all_text(t("bible-panel-select-all"));
        model.set_layout_choices(strings(
            LAYOUT_NAMES.iter().map(|id| self.text.text(id)).collect(),
        ));
    }

    #[allow(clippy::too_many_lines, reason = "one short callback each")]
    pub(super) fn connect_bible(&self) {
        let weak = self.this.clone();
        let with = move |f: &dyn Fn(&Operator)| {
            if let Some(operator) = weak.upgrade() {
                f(&operator);
            }
        };
        let model = self.window.global::<BibleModel<'_>>();
        {
            let with = with.clone();
            model.on_bible_chosen(move |index| {
                opal_crash::guard(|| with(&|o| o.bible_chosen(index)));
            });
        }
        {
            let with = with.clone();
            model.on_second_chosen(move |_| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.remember_bibles();
                        o.schedule_bible_preview();
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_layout_chosen(move || {
                opal_crash::guard(|| with(&Operator::schedule_bible_preview));
            });
        }
        {
            let with = with.clone();
            model.on_verse_clicked(move |index, add, extend| {
                opal_crash::guard(|| with(&|o| o.verse_clicked(index, add, extend)));
            });
        }
        {
            let with = with.clone();
            model.on_extend_selection(move |step| {
                opal_crash::guard(|| with(&|o| o.extend_verses(step)));
            });
        }
        {
            let with = with.clone();
            model.on_select_all(move || {
                opal_crash::guard(|| {
                    with(&|o| {
                        let count = o.bible.borrow().rows.len();
                        o.choose_verses((0..count).collect(), Some(0), count.checked_sub(1));
                    });
                });
            });
        }
        {
            let weak = self.this.clone();
            model.on_list_key(move |text, control, alt, shift, meta| {
                opal_crash::guard(|| {
                    let press = crate::shortcuts::KeyPress {
                        text: text.to_string(),
                        control,
                        alt,
                        shift,
                        meta,
                    };
                    if !press.is_select_all() {
                        return false;
                    }
                    let Some(operator) = weak.upgrade() else {
                        return false;
                    };
                    operator
                        .window
                        .global::<BibleModel<'_>>()
                        .invoke_select_all();
                    true
                })
            });
        }
        {
            let with = with.clone();
            model.on_clear_selection(move || {
                opal_crash::guard(|| {
                    with(&|o| o.choose_verses(std::collections::BTreeSet::new(), None, None));
                });
            });
        }
        {
            let with = with.clone();
            model.on_reference_edited(move |text| {
                opal_crash::guard(|| {
                    with(&|o| {
                        o.bible.borrow_mut().attempted = false;
                        o.show_book_suggestions(&text);
                        o.bible_lookup(text.to_string());
                    });
                });
            });
        }
        {
            let with = with.clone();
            model.on_show(move || opal_crash::guard(|| with(&Operator::bible_show)));
        }
        {
            let with = with.clone();
            model.on_attempt(move || opal_crash::guard(|| with(&Operator::bible_attempt)));
        }
        {
            let with = with.clone();
            model.on_add_to_service(move || {
                opal_crash::guard(|| with(&Operator::bible_add_to_service));
            });
        }
        {
            let with = with.clone();
            model.on_get_bible(move || opal_crash::guard(|| with(&Operator::open_get_bible)));
        }
        {
            let with = with.clone();
            model.on_add_bundled(move || {
                opal_crash::guard(|| with(&Operator::install_bundled_bibles));
            });
        }
        {
            let with = with.clone();
            model
                .on_edit_details(move || opal_crash::guard(|| with(&Operator::open_bible_details)));
        }
        model.on_import(move || opal_crash::guard(|| with(&Operator::bible_import)));
    }

    /// Book names or separators may have changed: the passage typed is
    /// shown again.
    pub(super) fn bible_names_changed(&self) {
        let reference = self
            .window
            .global::<BibleModel<'_>>()
            .get_reference()
            .to_string();
        if !reference.trim().is_empty() {
            self.bible_lookup(reference);
        }
    }

    /// Opens the chosen Bible's details to change them.
    pub(super) fn open_bible_details(&self) {
        let chosen = self.bible.borrow().bible.clone();
        if let Some(id) = chosen {
            self.open_details_of(&id);
        }
    }

    /// Opens the details of the Bible `id` to change them.
    pub(super) fn open_details_of(&self, id: &str) {
        let summary = {
            let mut view = self.bible.borrow_mut();
            view.details_for = Some(id.to_owned());
            view.bibles.iter().find(|b| b.id == id).cloned()
        };
        let Some(summary) = summary else { return };
        let (tags, chosen) = bible_languages(summary.language.as_deref());
        let names: Vec<String> = tags.iter().map(|tag| language_label(tag)).collect();
        self.bible.borrow_mut().details_languages = tags;
        let model = self.window.global::<BibleDetailsModel<'_>>();
        model.set_languages(strings(names));
        model.set_language_index(chosen.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1));
        model.set_name(summary.name.as_str().into());
        model.set_abbreviation(summary.abbreviation.as_str().into());
        model.set_attribution(summary.attribution.unwrap_or_default().into());
        model.set_copyright(summary.copyright.unwrap_or_default().into());
        model.set_open(true);
    }

    pub(super) fn set_bible_details_texts(&self) {
        let model = self.window.global::<BibleDetailsModel<'_>>();
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        model.set_heading(t("bible-details-heading"));
        model.set_name_label(t("bible-details-name"));
        model.set_abbreviation_label(t("bible-details-abbreviation"));
        model.set_abbreviation_hint(t("bible-name-abbreviation-hint"));
        model.set_attribution_hint(t("bible-details-attribution-hint"));
        model.set_attribution_label(t("bible-details-attribution"));
        model.set_copyright_hint(t("bible-details-copyright-hint"));
        model.set_copyright_label(t("bible-details-copyright"));
        model.set_language_label(t("bible-name-language"));
        model.set_save_text(t("bible-details-save"));
        model.set_cancel_text(t("bible-details-cancel"));
    }

    pub(super) fn connect_bible_details(&self) {
        let model = self.window.global::<BibleDetailsModel<'_>>();
        let weak = self.this.clone();
        model.on_cancelled(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator
                        .window
                        .global::<BibleDetailsModel<'_>>()
                        .set_open(false);
                }
            });
        });
        let weak = self.this.clone();
        model.on_accepted(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.save_bible_details();
                }
            });
        });
    }

    /// Saves the details as typed (`bible.set_details`).
    fn save_bible_details(&self) {
        let model = self.window.global::<BibleDetailsModel<'_>>();
        let name = model.get_name().trim().to_owned();
        let Some(bible) = self.bible.borrow().details_for.clone() else {
            model.set_open(false);
            return;
        };
        let language = usize::try_from(model.get_language_index())
            .ok()
            .and_then(|at| self.bible.borrow().details_languages.get(at).cloned());
        if name.is_empty() {
            return;
        }
        model.set_open(false);
        self.dispatch(
            opal_api::SetBibleDetails {
                bible,
                name: Some(name),
                abbreviation: Some(model.get_abbreviation().trim().to_owned()),
                attribution: Some(model.get_attribution().trim().to_owned()),
                copyright: Some(model.get_copyright().trim().to_owned()),
                language,
            }
            .into(),
        );
    }

    /// Lists the Bibles Opal ships for the empty Bible panel; with
    /// `installing`, how far their install has gone (how many are in).
    fn show_bundled_bibles(&self, installing: Option<usize>) {
        let model = self.window.global::<BibleModel<'_>>();
        let total = opal_bible::bundled::LISTED.len();
        let rows: Vec<BundledBible> = opal_bible::bundled::LISTED
            .iter()
            .enumerate()
            .map(|(index, (_, abbreviation, name))| {
                let (state, id) = match installing {
                    Some(done) if index < done => (2, "bible-panel-bundled-done"),
                    Some(done) if index == done => (1, "bible-panel-bundled-installing"),
                    Some(_) => (0, "bible-panel-bundled-waiting"),
                    None => (0, ""),
                };
                BundledBible {
                    abbreviation: (*abbreviation).into(),
                    name: (*name).into(),
                    state,
                    state_text: if id.is_empty() {
                        SharedString::new()
                    } else {
                        self.text.text(id).into()
                    },
                }
            })
            .collect();
        model.set_bundled(ModelRc::new(VecModel::from(rows)));
        model.set_installing(installing.is_some());
        if let Some(done) = installing {
            model.set_installing_text(
                self.text
                    .text_with(
                        "bible-panel-installing",
                        &[
                            ("number", &(done + 1).min(total).to_string()),
                            ("total", &total.to_string()),
                        ],
                    )
                    .into(),
            );
        }
    }

    /// Install Bibles: adds Opal's own Bibles one at a time, so the panel
    /// shows each going in, then the Bible search takes its place.
    pub(super) fn install_bundled_bibles(&self) {
        if self.window.global::<BibleModel<'_>>().get_installing() {
            return;
        }
        self.show_bundled_bibles(Some(0));
        let operator = self.rc();
        spawn(async move {
            for (index, (file, _, _)) in opal_bible::bundled::LISTED.iter().enumerate() {
                let command = opal_api::AddBundledBibles {
                    bible: Some((*file).to_owned()),
                };
                if let Err(error) = operator.core.dispatch(command).await {
                    operator.show_error(&error);
                    break;
                }
                operator.show_bundled_bibles(Some(index + 1));
            }
            operator.show_bundled_bibles(None);
        });
    }

    /// Reads the library's Bibles again, keeping the one chosen.
    pub(super) async fn refresh_bibles(&self) {
        let Ok(list) = self.core.ask(ListBibles {}).await else {
            // No library open.
            *self.bible.borrow_mut() = BibleView::default();
            self.window.global::<BibleModel<'_>>().set_has_bibles(false);
            return;
        };
        let model = self.window.global::<BibleModel<'_>>();
        // The first time round, the Bibles chosen last time.
        let remembered = if self.bible.borrow().restored {
            None
        } else {
            self.core
                .ask(opal_api::GetSettings {})
                .await
                .ok()
                .map(|settings| settings.bible_choice)
        };
        {
            let mut view = self.bible.borrow_mut();
            view.bibles = list.bibles;
            view.restored = true;
            let position = |view: &BibleView, id: &Option<String>| {
                id.as_ref()
                    .and_then(|id| view.bibles.iter().position(|b| &b.id == id))
            };
            let keep = position(&view, &view.bible.clone())
                .or_else(|| remembered.as_ref().and_then(|r| position(&view, &r.bible)));
            let index = keep.or((!view.bibles.is_empty()).then_some(0));
            view.bible = index.map(|i| view.bibles[i].id.clone());
            model.set_has_bibles(!view.bibles.is_empty());
            let names: Vec<String> = view
                .bibles
                .iter()
                .map(|b| {
                    if b.abbreviation.is_empty() || b.abbreviation == b.name {
                        b.name.clone()
                    } else {
                        format!("{} · {}", b.abbreviation, b.name)
                    }
                })
                .collect();
            let mut second = vec![self.text.text("bible-panel-second-none")];
            second.extend(names.iter().cloned());
            model.set_second_choices(strings(second));
            if let Some(at) = remembered
                .as_ref()
                .and_then(|r| position(&view, &r.second_bible))
            {
                model.set_second_index(i32::try_from(at + 1).unwrap_or(0));
            } else if usize::try_from(model.get_second_index()).unwrap_or(0) > view.bibles.len() {
                model.set_second_index(0);
            }
            model.set_bibles(strings(names));
            model.set_bible_index(index.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1));
        }
        self.bible_names_changed();
        self.load_book_names().await;
    }

    /// Reads the chosen Bible's book names, for suggesting them.
    async fn load_book_names(&self) {
        let Some(bible) = self.bible.borrow().bible.clone() else {
            return;
        };
        let names: Vec<String> = match self.core.ask(opal_api::GetBibleBooks { bible }).await {
            Ok(books) => books
                .books
                .into_iter()
                .flat_map(|book| {
                    let mut names = book.names;
                    if names.is_empty() {
                        names.push(book.name);
                    }
                    names
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        self.bible.borrow_mut().book_names = names;
    }

    /// Suggests the book names `typed` could be the start of.
    fn show_book_suggestions(&self, typed: &str) {
        let found = book_suggestions(&self.bible.borrow().book_names, typed);
        let model = self.window.global::<BibleModel<'_>>();
        model.set_suggestion_index(0);
        model.set_suggestions(strings(found));
    }

    /// Return in the reference field: the passage goes live, or what is
    /// wrong with the reference shows.
    fn bible_attempt(&self) {
        let model = self.window.global::<BibleModel<'_>>();
        model.set_suggestions(ModelRc::default());
        let problem = {
            let mut view = self.bible.borrow_mut();
            view.attempted = true;
            view.problem.clone()
        };
        if let Some((text, level)) = problem {
            model.set_problem(text.into());
            model.set_problem_level(level);
            return;
        }
        if model.get_searching() {
            return;
        }
        // Still being looked up: its answer shows what went wrong, if
        // anything, or goes live.
        if model.get_verses().row_count() > 0 {
            self.bible.borrow_mut().attempted = false;
            self.bible_show();
        }
    }

    /// What is wrong with the reference as typed: shown only once the
    /// operator has asked for it (`attempted`), and kept until then.
    fn set_bible_problem(&self, problem: Option<(String, crate::InfoSeverity)>) {
        let attempted = {
            let mut view = self.bible.borrow_mut();
            view.problem.clone_from(&problem);
            view.attempted
        };
        let model = self.window.global::<BibleModel<'_>>();
        match problem.filter(|_| attempted) {
            Some((text, level)) => {
                model.set_problem(text.into());
                model.set_problem_level(level);
            }
            None => model.set_problem(SharedString::new()),
        }
    }

    fn bible_chosen(&self, index: i32) {
        let bible = {
            let mut view = self.bible.borrow_mut();
            let chosen = usize::try_from(index)
                .ok()
                .and_then(|i| view.bibles.get(i))
                .map(|b| b.id.clone());
            view.bible.clone_from(&chosen);
            chosen
        };
        if bible.is_none() {
            return;
        }
        self.remember_bibles();
        self.bible_names_changed();
        let operator = self.rc();
        spawn(async move { operator.load_book_names().await });
    }

    /// Keeps the Bibles now chosen for next time (`settings.set_bible_choice`).
    fn remember_bibles(&self) {
        let bible = self.bible.borrow().bible.clone();
        self.dispatch(
            opal_api::SetBibleChoice {
                bible,
                second_bible: self.bible_second(),
            }
            .into(),
        );
    }

    /// Starts the layout style at this computer's default.
    pub(super) fn show_bible_defaults(&self, defaults: &opal_api::ItemDefaults) {
        self.window
            .global::<BibleModel<'_>>()
            .set_layout_index(layout_index(defaults.verse_layout));
    }

    /// Finds the typed reference and shows its verses.
    ///
    /// The verses found stay while the next are looked for, so the table
    /// doesn't empty and fill as each letter is typed.
    pub(super) fn bible_lookup(&self, reference: String) {
        let model = self.window.global::<BibleModel<'_>>();
        let Some(bible) = self.bible.borrow().bible.clone() else {
            return;
        };
        if reference.trim().is_empty() {
            model.set_searching(false);
            self.set_bible_problem(None);
            model.set_heading(SharedString::new());
            model.set_verses(ModelRc::default());
            return;
        }
        let lookup = {
            let mut view = self.bible.borrow_mut();
            view.lookups += 1;
            view.lookups
        };
        let operator = self.rc();
        spawn(async move {
            let found = operator
                .core
                .ask(GetPassage {
                    bible: bible.clone(),
                    reference: reference.clone(),
                })
                .await;
            if operator.bible.borrow().lookups != lookup {
                return;
            }
            let model = operator.window.global::<BibleModel<'_>>();
            match found {
                Ok(passage) if !passage.verses.is_empty() => {
                    let chapters = passage
                        .verses
                        .first()
                        .zip(passage.verses.last())
                        .is_some_and(|(a, b)| a.chapter != b.chapter || a.book != b.book);
                    let verses = table_rows(&passage.verses, chapters);
                    model.set_searching(false);
                    model.set_heading(passage.reference.as_str().into());
                    model.set_shown_reference(passage.reference.as_str().into());
                    model.set_verses(ModelRc::new(VecModel::from(verses)));
                    {
                        let mut view = operator.bible.borrow_mut();
                        view.rows = passage.verses;
                        view.chosen.clear();
                        view.anchor = None;
                        view.reach = None;
                    }
                    model.set_chosen_count(0);
                    model.set_chosen_reference(SharedString::new());
                    operator.set_bible_problem(None);
                    if names_a_chapter(&reference) {
                        operator.schedule_bible_preview();
                    }
                    // Return was pressed before the verses were found.
                    if operator.bible.borrow().attempted {
                        operator.bible.borrow_mut().attempted = false;
                        operator.bible_show();
                    }
                }
                Ok(_) => {
                    model.set_verses(ModelRc::default());
                    model.set_heading(SharedString::new());
                    operator.set_bible_problem(Some((
                        operator.text.text("bible-panel-not-found"),
                        crate::InfoSeverity::Error,
                    )));
                }
                Err(_)
                    if reference
                        .trim()
                        .chars()
                        .filter(|c| c.is_alphabetic())
                        .count()
                        >= 3 =>
                {
                    // Not a reference: find verses with these words, once
                    // typing pauses (each letter would start a search).
                    let weak = operator.this.clone();
                    slint::Timer::single_shot(SEARCH_PAUSE, move || {
                        opal_crash::guard(|| {
                            let Some(operator) = weak.upgrade() else {
                                return;
                            };
                            if operator.bible.borrow().lookups != lookup {
                                return;
                            }
                            spawn(async move {
                                operator.bible_search(bible, reference, lookup).await;
                            });
                        });
                    });
                }
                Err(_) => {
                    // Still typing, most likely: what was found stays until
                    // there's something new, and the problem is said only
                    // once Return asks for it.
                    operator.set_bible_problem(Some((
                        operator.text.text("bible-panel-unreadable"),
                        crate::InfoSeverity::Error,
                    )));
                }
            }
        });
    }

    /// Shows the verses of `bible` with the words of `text`.
    async fn bible_search(&self, bible: String, text: String, lookup: u64) {
        let found = self
            .core
            .ask(opal_api::SearchBible {
                bible,
                text: text.clone(),
                limit: Some(200),
            })
            .await;
        if self.bible.borrow().lookups != lookup {
            return;
        }
        let model = self.window.global::<BibleModel<'_>>();
        let Ok(found) = found else {
            model.set_verses(ModelRc::default());
            model.set_heading(SharedString::new());
            self.set_bible_problem(Some((
                self.text.text("bible-panel-unreadable"),
                crate::InfoSeverity::Error,
            )));
            return;
        };
        let shown = found.verses.len().to_string();
        let total = found.total.to_string();
        let words = text.trim().to_owned();
        let heading = if found.total == 0 {
            String::new()
        } else if found.verses.len() < usize::try_from(found.total).unwrap_or(usize::MAX) {
            self.text.text_with(
                "bible-panel-found-some",
                &[("shown", &shown), ("total", &total), ("words", &words)],
            )
        } else {
            self.text
                .text_with("bible-panel-found", &[("total", &total), ("words", &words)])
        };
        let rows: Vec<BibleVerse> = found
            .verses
            .iter()
            .map(|v| BibleVerse {
                number: v.reference.as_str().into(),
                text: v.text.as_str().into(),
                styled: slint::StyledText::from_plain_text(&v.text),
                styled_dark: slint::StyledText::from_plain_text(&v.text),
                heading: SharedString::new(),
                selected: false,
            })
            .collect();
        let shown = {
            let mut view = self.bible.borrow_mut();
            view.rows = found
                .verses
                .into_iter()
                .map(|v| opal_api::PassageVerseText {
                    book: v.book,
                    chapter: v.chapter,
                    verse: v.verse,
                    text: v.text,
                    wj: Vec::new(),
                    headings: Vec::new(),
                    notes: Vec::new(),
                })
                .collect();
            view.chosen.clear();
            view.anchor = None;
            view.reach = None;
            every_reference(&view.rows)
        };
        model.set_shown_reference(shown.into());
        model.set_chosen_count(0);
        model.set_chosen_reference(SharedString::new());
        model.set_searching(true);
        model.set_heading(heading.into());
        model.set_verses(ModelRc::new(VecModel::from(rows)));
        // Nothing found is a fact about the words, not an error.
        self.set_bible_problem((found.total == 0).then(|| {
            (
                self.text
                    .text_with("bible-panel-found-none", &[("words", &words)]),
                crate::InfoSeverity::Informational,
            )
        }));
    }

    /// Shows the chosen passage live.
    pub(super) fn bible_show(&self) {
        let Some((bible, reference, layout)) = self.bible_passage() else {
            return;
        };
        self.dispatch(
            ShowPassage {
                bible,
                reference,
                verse_layout: layout,
                second_bible: self.bible_second(),
            }
            .into(),
        );
    }

    /// Every Bible's id: the one chosen in the Bible panel first, then the
    /// rest by name.
    pub(super) fn bibles_chosen_first(&self) -> Vec<String> {
        let view = self.bible.borrow();
        let mut rest: Vec<&BibleSummary> = view
            .bibles
            .iter()
            .filter(|bible| view.bible.as_ref() != Some(&bible.id))
            .collect();
        rest.sort_by_cached_key(|bible| bible.name.to_lowercase());
        view.bible
            .iter()
            .filter(|id| view.bibles.iter().any(|bible| &bible.id == *id))
            .cloned()
            .chain(rest.into_iter().map(|bible| bible.id.clone()))
            .collect()
    }

    /// The second translation chosen to go under the first, if any.
    fn bible_second(&self) -> Option<String> {
        let model = self.window.global::<BibleModel<'_>>();
        let index = usize::try_from(model.get_second_index() - 1).ok()?;
        let view = self.bible.borrow();
        let second = view.bibles.get(index)?.id.clone();
        // The same Bible twice is just the one.
        (view.bible.as_ref() != Some(&second)).then_some(second)
    }

    /// The chosen passage, as the Bible, reference and layout style: the
    /// verses chosen in the table, or all of them.
    fn bible_passage(&self) -> Option<(String, String, Option<opal_api::VerseLayout>)> {
        let model = self.window.global::<BibleModel<'_>>();
        let view = self.bible.borrow();
        let bible = view.bible.clone()?;
        // None chosen: the passage typed, or every verse found by its words.
        let reference = chosen_reference(&view.rows, &view.chosen).unwrap_or_else(|| {
            if model.get_searching() {
                every_reference(&view.rows)
            } else {
                model.get_reference().to_string()
            }
        });
        if reference.trim().is_empty() {
            return None;
        }
        Some((bible, reference, layout_at(model.get_layout_index())))
    }

    /// A verse in the table is clicked: it alone is chosen, or with
    /// Ctrl/⌘ (`add`) it is added or taken away, or with Shift (`extend`)
    /// the verses from the last one clicked to it are chosen.
    fn verse_clicked(&self, index: i32, add: bool, extend: bool) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let (mut chosen, anchor) = {
            let view = self.bible.borrow();
            if index >= view.rows.len() {
                return;
            }
            (view.chosen.clone(), view.anchor)
        };
        match (extend, anchor) {
            (true, Some(anchor)) => {
                let range = anchor.min(index)..=anchor.max(index);
                if !add {
                    chosen.clear();
                }
                chosen.extend(range);
                self.choose_verses(chosen, Some(anchor), Some(index));
            }
            _ if add => {
                if !chosen.remove(&index) {
                    chosen.insert(index);
                }
                self.choose_verses(chosen, Some(index), Some(index));
            }
            _ => {
                // Clicking the only verse chosen chooses none: all again.
                if chosen.len() == 1 && chosen.contains(&index) {
                    self.choose_verses(std::collections::BTreeSet::new(), None, None);
                } else {
                    self.choose_verses([index].into(), Some(index), Some(index));
                }
            }
        }
    }

    /// Shift+↑ or ↓ in the table: the range from the anchor reaches one
    /// verse further (`step` -1 or 1).
    fn extend_verses(&self, step: i32) {
        let (count, anchor, reach) = {
            let view = self.bible.borrow();
            (view.rows.len(), view.anchor, view.reach)
        };
        if count == 0 {
            return;
        }
        let anchor = anchor.unwrap_or(if step < 0 { count - 1 } else { 0 });
        let from = reach.unwrap_or(anchor);
        let reach = if step < 0 {
            from.saturating_sub(1)
        } else {
            (from + 1).min(count - 1)
        };
        let reach = if self.bible.borrow().anchor.is_none() {
            anchor
        } else {
            reach
        };
        let chosen = (anchor.min(reach)..=anchor.max(reach)).collect();
        self.choose_verses(chosen, Some(anchor), Some(reach));
    }

    /// Chooses `chosen` rows of the table, marks them, and Preview follows.
    fn choose_verses(
        &self,
        chosen: std::collections::BTreeSet<usize>,
        anchor: Option<usize>,
        reach: Option<usize>,
    ) {
        let reference = {
            let mut view = self.bible.borrow_mut();
            if view.rows.is_empty() {
                return;
            }
            view.chosen = chosen;
            view.anchor = anchor;
            view.reach = reach;
            chosen_reference(&view.rows, &view.chosen)
        };
        let model = self.window.global::<BibleModel<'_>>();
        let verses = model.get_verses();
        let view = self.bible.borrow();
        for row in 0..verses.row_count() {
            if let Some(mut verse) = verses.row_data(row) {
                let selected = view.chosen.contains(&row);
                if verse.selected != selected {
                    verse.selected = selected;
                    verses.set_row_data(row, verse);
                }
            }
        }
        model.set_chosen_count(i32::try_from(view.chosen.len()).unwrap_or(i32::MAX));
        model.set_chosen_reference(reference.unwrap_or_default().into());
        drop(view);
        self.schedule_bible_preview();
    }

    /// Preview shows the passage as it would go to the service or Live,
    /// 250 ms after the last change: a passage once a chapter is typed,
    /// verses found by their words once they are chosen.
    fn schedule_bible_preview(&self) {
        let ready = {
            let view = self.bible.borrow();
            let model = self.window.global::<BibleModel<'_>>();
            !view.rows.is_empty()
                // Words found follow from the first choice (a search
                // itself doesn't fill Preview); a passage once it names a
                // chapter.
                && (model.get_searching() || names_a_chapter(&model.get_reference()))
        };
        if !ready {
            return;
        }
        let ticket = {
            let mut view = self.bible.borrow_mut();
            view.previews += 1;
            view.previews
        };
        let weak = self.this.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(250), move || {
            opal_crash::guard(|| {
                let Some(operator) = weak.upgrade() else {
                    return;
                };
                if operator.bible.borrow().previews != ticket {
                    return;
                }
                let Some((bible, reference, verse_layout)) = operator.bible_passage() else {
                    return;
                };
                let second_bible = operator.bible_second();
                let core = operator.core.clone();
                spawn(async move {
                    // A passage that can't be shown leaves Preview as it was.
                    let _ = core
                        .dispatch(opal_api::PreviewPassage {
                            bible,
                            reference,
                            second_bible,
                            verse_layout,
                        })
                        .await;
                });
            });
        });
    }

    /// Adds the passage to the service, starting one if none is open.
    fn bible_add_to_service(&self) {
        self.bible_add_to_service_at(None);
    }

    /// Adds the passage to the service at place `at` (the end when none),
    /// starting a service if none is open.
    pub(super) fn bible_add_to_service_at(&self, at: Option<usize>) {
        let Some((bible, reference, verse_layout)) = self.bible_passage() else {
            return;
        };
        let second_bible = self.bible_second();
        let operator = self.rc();
        let core = self.core.clone();
        spawn(async move {
            let add = || opal_api::AddPassageToService {
                bible: bible.clone(),
                reference: reference.clone(),
                verse_layout,
                second_bible: second_bible.clone(),
                at,
            };
            let mut result = core.dispatch(add()).await;
            if matches!(result, Err(opal_api::ApiError::NoService)) {
                result = match core
                    .dispatch(opal_api::NewService {
                        title: None,
                        date: None,
                    })
                    .await
                {
                    Ok(_) => core.dispatch(add()).await,
                    Err(error) => Err(error),
                };
            }
            if let Err(error) = result {
                operator.show_error(&error);
            }
        });
    }

    pub(super) fn bible_import(&self) {
        let operator = self.rc();
        spawn(async move {
            let text = &operator.text;
            let chosen = crate::pickers::open_files(
                &operator.window,
                &text.text("bible-panel-import-title"),
                &text.text("bible-panel-files"),
                &[
                    "xml", "osis", "usx", "usfm", "sfm", "json", "zip", "sqlite", "csv", "conf",
                ],
            )
            .await;
            if chosen.is_empty() {
                return;
            }
            let paths: Vec<String> = chosen
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            // Read the files first, so the name can be checked: many give
            // only a code, such as ENGLISHNLT.
            match operator
                .core
                .ask(InspectBibleFiles {
                    paths: paths.clone(),
                })
                .await
            {
                Ok(info) => operator.ask_bible_name(paths, &info),
                Err(error) => operator.show_error(&error),
            }
        });
    }

    pub(super) fn set_bible_name_texts(&self) {
        let model = self.window.global::<BibleNameModel<'_>>();
        let t = |id: &str| -> slint::SharedString { self.text.text(id).into() };
        model.set_heading(t("bible-name-heading"));
        model.set_name_label(t("bible-name-name"));
        model.set_abbreviation_label(t("bible-name-abbreviation"));
        model.set_abbreviation_hint(t("bible-name-abbreviation-hint"));
        model.set_language_label(t("bible-name-language"));
        model.set_licence_text(t("bible-name-licence"));
        model.set_add_text(t("bible-name-add"));
        model.set_cancel_text(t("bible-name-cancel"));
    }

    pub(super) fn connect_bible_name(&self) {
        let model = self.window.global::<BibleNameModel<'_>>();
        let weak = self.this.clone();
        model.on_cancelled(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.bible_naming.borrow_mut().clear();
                    operator
                        .window
                        .global::<BibleNameModel<'_>>()
                        .set_open(false);
                }
            });
        });
        let weak = self.this.clone();
        model.on_accepted(move || {
            opal_crash::guard(|| {
                if let Some(operator) = weak.upgrade() {
                    operator.import_named_bible();
                }
            });
        });
    }

    /// Asks for the name of the Bible in `paths`, filled in from `info`.
    pub(super) fn ask_bible_name(&self, paths: Vec<String>, info: &BibleFileInfo) {
        let file = match paths.as_slice() {
            [one] => std::path::Path::new(one)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
            _ => None,
        };
        let books = info.books.to_string();
        let summary = match file {
            Some(file) => self
                .text
                .text_with("bible-name-summary", &[("file", &file)]),
            None => self.text.text_with(
                "bible-name-summary-files",
                &[("count", &paths.len().to_string())],
            ),
        };
        let summary = if info.unrecognised_books.is_empty() {
            summary
        } else {
            let unplaced = self.text.text_with(
                "bible-name-unplaced",
                &[
                    ("names", &info.unrecognised_books.join(", ")),
                    ("count", &info.unrecognised_books.len().to_string()),
                ],
            );
            format!("{summary} {unplaced}")
        };
        *self.bible_naming.borrow_mut() = paths;
        let (tags, chosen) = bible_languages(info.language.as_deref());
        let names: Vec<String> = tags.iter().map(|tag| language_label(tag)).collect();
        *self.bible_naming_languages.borrow_mut() = tags;
        let yes_no = |marked: bool| {
            self.text
                .text(if marked { "bibles-yes" } else { "bibles-no" })
        };
        // In Manage Bibles' order, two to a row.
        let marks = [
            ("bibles-column-books", books),
            ("bibles-column-paragraphs", yes_no(info.paragraphs)),
            ("bibles-column-words-of-jesus", yes_no(info.words_of_jesus)),
            ("bibles-column-headings", yes_no(info.headings)),
            ("bibles-column-notes", yes_no(info.notes)),
        ];
        let model = self.window.global::<BibleNameModel<'_>>();
        model.set_summary(summary.into());
        model.set_name(info.name.trim().into());
        model.set_abbreviation(info.abbreviation.trim().into());
        model.set_languages(strings(names));
        model.set_language_index(chosen.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1));
        model.set_mark_names(strings(
            marks.iter().map(|(id, _)| self.text.text(id)).collect(),
        ));
        model.set_mark_values(strings(
            marks.iter().map(|(_, value)| value.clone()).collect(),
        ));
        model.set_open(true);
    }

    /// Imports the Bible waiting to be named, with the name given.
    fn import_named_bible(&self) {
        let model = self.window.global::<BibleNameModel<'_>>();
        let name = model.get_name().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let abbreviation = model.get_abbreviation().trim().to_owned();
        let Some(language) = usize::try_from(model.get_language_index())
            .ok()
            .and_then(|at| self.bible_naming_languages.borrow().get(at).cloned())
        else {
            return;
        };
        let paths = std::mem::take(&mut *self.bible_naming.borrow_mut());
        model.set_open(false);
        if paths.is_empty() {
            return;
        }
        let operator = self.rc();
        spawn(async move {
            match operator
                .core
                .dispatch(ImportBible {
                    paths,
                    name: Some(name),
                    abbreviation: (!abbreviation.is_empty()).then_some(abbreviation),
                    language: Some(language),
                    ..ImportBible::default()
                })
                .await
            {
                Ok(_) => operator.refresh_bibles().await,
                Err(error) => operator.show_error(&error),
            }
        });
    }
}

/// A language's name in the list, from its tag.
fn language_label(tag: &str) -> String {
    super::translations::language_name(&opal_model::LanguageTag::from(tag), &[])
}

/// The languages an imported Bible may be in: Opal's list, with the
/// files' own first when it isn't on it. Also which one the files give,
/// if any, to start with.
fn bible_languages(given: Option<&str>) -> (Vec<String>, Option<usize>) {
    let mut tags: Vec<String> = super::translations::LANGUAGES
        .iter()
        .map(|(tag, _)| (*tag).to_owned())
        .collect();
    let given = given.map(str::trim).filter(|tag| !tag.is_empty());
    let chosen = given.map(|given| {
        tags.iter()
            .position(|tag| tag.eq_ignore_ascii_case(given))
            .unwrap_or_else(|| {
                tags.insert(0, given.to_owned());
                0
            })
    });
    (tags, chosen)
}

#[cfg(test)]
mod tests {
    use super::{bible_languages, book_suggestions};

    #[test]
    fn an_imported_bible_starts_with_the_language_its_files_give() {
        let (tags, chosen) = bible_languages(Some("EN"));
        assert_eq!(chosen.map(|at| tags[at].as_str()), Some("en"));
        let (tags, chosen) = bible_languages(Some("haw"));
        assert_eq!((chosen, tags[0].as_str()), (Some(0), "haw"));
        let (tags, chosen) = bible_languages(None);
        assert_eq!(chosen, None);
        assert_eq!(tags.len(), super::super::translations::LANGUAGES.len());
        assert_eq!(bible_languages(Some(" ")).1, None);
    }

    fn names() -> Vec<String> {
        [
            "Genesis", "Exodus", "John", "1 John", "2 John", "Jonah", "Job", "Jean",
        ]
        .map(str::to_owned)
        .to_vec()
    }

    #[test]
    fn book_names_are_suggested_while_a_book_is_typed() {
        assert_eq!(book_suggestions(&names(), "jo"), ["John", "Jonah", "Job"]);
        assert_eq!(book_suggestions(&names(), "1 j"), ["1 John"]);
        assert_eq!(book_suggestions(&names(), "1j"), ["1 John"]);
        assert_eq!(book_suggestions(&names(), "  ge"), ["Genesis"]);
        // A name typed in full, or a chapter after it, needs nothing more.
        assert_eq!(book_suggestions(&names(), "John"), Vec::<String>::new());
        assert_eq!(book_suggestions(&names(), "John 3"), Vec::<String>::new());
        assert_eq!(book_suggestions(&names(), "2"), Vec::<String>::new());
        assert_eq!(book_suggestions(&names(), ""), Vec::<String>::new());
    }
}

#[cfg(test)]
mod chosen_tests {
    use std::collections::BTreeSet;

    use super::{caller, chosen_reference, names_a_chapter, verse_markdown};

    fn row(book: &str, chapter: u16, verse: u16) -> opal_api::PassageVerseText {
        opal_api::PassageVerseText {
            book: book.into(),
            chapter,
            verse,
            text: format!("Verse {verse}."),
            wj: Vec::new(),
            headings: Vec::new(),
            notes: Vec::new(),
        }
    }

    #[test]
    fn the_chosen_verses_make_a_reference() {
        let rows: Vec<_> = (28..=34)
            .map(|v| row("Mark", 12, v))
            .chain([row("Mark", 13, 1), row("Mark", 13, 2)])
            .collect();
        let chosen = |rows_at: &[usize]| -> BTreeSet<usize> { rows_at.iter().copied().collect() };
        assert_eq!(chosen_reference(&rows, &chosen(&[])), None);
        assert_eq!(
            chosen_reference(&rows, &chosen(&[1, 2, 3])).as_deref(),
            Some("Mark 12:29-31")
        );
        assert_eq!(
            chosen_reference(&rows, &chosen(&[0, 2, 3])).as_deref(),
            Some("Mark 12:28, 30-31")
        );
        assert_eq!(
            chosen_reference(&rows, &chosen(&[6, 7, 8])).as_deref(),
            Some("Mark 12:34-13:2")
        );
        // Across chapters, and on in the same chapter after a gap.
        assert_eq!(
            chosen_reference(&rows, &chosen(&[5, 6, 7, 8])).as_deref(),
            Some("Mark 12:33-13:2")
        );
        assert_eq!(
            chosen_reference(&rows, &chosen(&[0, 6, 7])).as_deref(),
            Some("Mark 12:28, 34-13:1")
        );
        assert_eq!(
            chosen_reference(&rows, &chosen(&[3, 8])).as_deref(),
            Some("Mark 12:31; Mark 13:2")
        );
    }

    #[test]
    fn a_chapter_is_needed_before_preview_fills() {
        assert!(names_a_chapter("John 3"));
        assert!(names_a_chapter("1 John 3:1"));
        assert!(!names_a_chapter("John"));
        assert!(!names_a_chapter("1 John"));
    }

    #[test]
    fn footnote_letters_count_on_past_z() {
        assert_eq!(caller(0), "a");
        assert_eq!(caller(25), "z");
        assert_eq!(caller(26), "aa");
    }

    #[test]
    fn the_words_of_jesus_and_notes_are_marked_up() {
        let mut verse = row("Mark", 12, 31);
        verse.text = "He said, *Love* your neighbour. Then".into();
        verse.wj = vec![(9, 31)];
        verse.notes = vec![(31, "Leviticus 19:18".into())];
        assert_eq!(
            verse_markdown(&verse, 1, "#red", "#blue"),
            "He said\\, <font color=\"#red\">\\*Love\\* your neighbour\\.</font><font color=\"#blue\">b</font> Then"
        );
        // Slint reads it.
        let markdown = verse_markdown(&verse, 0, super::JESUS_LIGHT, super::NOTE_LIGHT);
        assert!(
            slint::StyledText::from_markdown(&markdown).is_ok(),
            "{markdown}"
        );
    }
}
