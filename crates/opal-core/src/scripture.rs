//! Bible passages shown live.
//!
//! A passage goes live as a slides item made on the spot: one section per
//! part of the reference (labelled with it, such as "John 3:16–18"), its
//! verses grouped onto slides, each verse starting with its number raised
//! (unless numbers are turned off).
//! The title is the whole reference with the Bible's short name, and the
//! Bible's copyright line goes in the copyright footer. The item is marked
//! with `opal:passage`, so the theme rule picks the Bible theme.
//!
//! With a second Bible, its words for the same verses come under the
//! first's on each slide, the way a song shows two languages: they are the
//! item's translation, and its default variation shows both. Two Bibles in
//! the same language are told apart by the second's short name
//! (`en` and `en-web`).
//!
//! **Whole verses, as many as fit.** With 0 verses on a slide, the item is
//! first made with a verse on each slide and marked (`"fit"` in its
//! marker). Once its theme is known, [`fit_verses`] puts as many whole
//! verses together as fit the theme's text box at its size, measured by
//! the outputs' own text layout (the [`crate::ports::TextFit`] port). A
//! verse is never split across slides; one too long for a slide of its own
//! shrinks as any text does.
//!
//! **Paragraphs and poetry.** A Bible that marks where its paragraphs and
//! lines of poetry start keeps them on the slides: a verse that starts a
//! paragraph starts a new line when verses run on, a mark inside a verse
//! starts a new line in any layout, and a line of poetry past the first
//! level is indented with two em spaces a level. Bibles without marks
//! show exactly as before. When verses are fitted later, which of them
//! start a new line is kept in the marker (`"lineStarts"`) until then.
//!
//! References are written with the separators and book names chosen in
//! the defaults ([`VerseStyle`]), and the chapter shows before a verse
//! number when a passage crosses chapters: with every verse, or only where
//! it changes.

use std::collections::{BTreeMap, HashMap};

use opal_bible::{Bible, Passage, Separators};
use opal_model::text::{Line, NOTE_KEY, Run, RunBody, RunRole, is_footnote_line, is_heading_line};
use opal_model::{
    Body, Item, ItemId, LanguageTag, LyricContent, MetadataKey, Section, SectionId, SectionText,
    SectionType, Slide, Variation, VariationId,
};

/// The metadata key that marks an item as a Bible passage: `{"bible": id,
/// "reference": text}`.
pub const PASSAGE_KEY: &str = "opal:passage";

/// The marker's field for a passage whose verses are still a slide each,
/// to be put together as they fit: the layout to join them in.
const FIT_KEY: &str = "fit";

/// The marker's field holding where each section's slides start, by
/// section id: `{"p1": ["3:16", "3:18"]}`.
const STARTS_KEY: &str = "starts";

/// The marker's fields holding, until the verses are fitted, which of each
/// section's verses (or words) start a new line: `{"p1": [0, 3]}`, for the
/// first Bible and the second.
const LINE_STARTS_KEY: &str = "lineStarts";
const LINE_STARTS_UNDER_KEY: &str = "lineStartsUnder";

/// What indents a line of poetry one level.
const INDENT: &str = "\u{2003}\u{2003}";

/// Most verses tried on one slide.
const MOST_ON_A_SLIDE: usize = 24;

/// Verses tried on a slide at first; more are tried only when all of these
/// fit.
const FIRST_TRIED: usize = 6;

/// Most words tried on one slide, when the verses run on and may carry on
/// onto the next slide (`Continuous`).
const MOST_WORDS_ON_A_SLIDE: usize = 160;

/// Words tried on a slide at first.
const FIRST_WORDS_TRIED: usize = 24;

/// The separators read and written when none are chosen: verse, range,
/// list and end, each a list of alternatives separated by `|`.
pub const DEFAULT_SEPARATORS: [&str; 4] = [
    opal_bible::reference::DEFAULT_VERSE,
    opal_bible::reference::DEFAULT_RANGE,
    opal_bible::reference::DEFAULT_LIST,
    opal_bible::reference::DEFAULT_END,
];

/// Verses on a slide when fitting can't be measured.
const UNMEASURED: usize = 2;

/// Whether `item` is a Bible passage.
#[must_use]
pub fn is_passage(item: &Item) -> bool {
    item.metadata.contains_key(&MetadataKey::new(PASSAGE_KEY))
}

/// How a passage's verses are written on its slides, and its references.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerseStyle {
    /// A raised number before each verse.
    pub numbers: bool,
    /// Brackets around the numbers.
    pub brackets: opal_api::VerseBrackets,
    /// How the verses go on the slides.
    pub layout: opal_api::VerseLayout,
    /// Across chapters, the chapter number only where it changes.
    pub new_chapters_only: bool,
    /// The marks between a reference's numbers.
    pub separators: Separators,
    /// Which names books go by.
    pub book_names: opal_api::BookNames,
}

impl VerseStyle {
    /// Numbers without brackets, a verse a slide, the usual references.
    #[must_use]
    pub fn numbered(numbers: bool) -> Self {
        Self {
            numbers,
            brackets: opal_api::VerseBrackets::None,
            layout: opal_api::VerseLayout::VersePerSlide,
            new_chapters_only: false,
            separators: Separators::default(),
            book_names: opal_api::BookNames::Bible,
        }
    }

    /// The style the defaults ask for.
    #[must_use]
    pub fn of(defaults: &opal_api::ItemDefaults) -> Self {
        Self {
            numbers: defaults.verse_numbers,
            brackets: defaults.verse_brackets,
            layout: defaults.verse_layout,
            new_chapters_only: defaults.new_chapters_only,
            separators: separators(&defaults.reference_separators),
            book_names: defaults.book_names,
        }
    }

    /// The name `bible`'s book `osis` goes by in this style.
    #[must_use]
    pub fn book_name(&self, bible: &Bible, osis: &str) -> String {
        book_name(bible, osis, self.book_names)
    }

    /// Reads `reference`, knowing `bible`'s own book names too.
    ///
    /// # Errors
    ///
    /// When it doesn't read as a reference.
    pub fn parse(
        &self,
        reference: &str,
        bible: &Bible,
    ) -> Result<Vec<Passage>, opal_bible::ReferenceError> {
        opal_bible::parse_with(reference, &self.separators, |name| {
            bible.find_book(name).or_else(|| application_book(name))
        })
    }

    /// `passages` written as one reference, with `bible`'s book names.
    #[must_use]
    pub fn reference(&self, passages: &[Passage], bible: &Bible) -> String {
        opal_bible::reference::display_with(passages, &self.separators, |book| {
            self.book_name(bible, book.osis)
        })
    }
}

/// The separators the defaults choose.
#[must_use]
pub fn separators(chosen: &opal_api::ReferenceSeparators) -> Separators {
    Separators::from_text(&chosen.verse, &chosen.range, &chosen.list, &chosen.end)
}

thread_local! {
    /// The books' names in the interface's language.
    static BOOK_NAMES: Option<opal_i18n::Localiser> = opal_i18n::Localiser::new(
        opal_i18n::DEFAULT_LOCALE,
        &[include_str!("../../../i18n/en-AU/bible-books.ftl")],
    )
    .ok();
}

/// The book `osis` in the interface's language, if it has a name for it.
fn application_name(osis: &str) -> Option<String> {
    let id = format!("bible-book-{osis}");
    BOOK_NAMES.with(|names| {
        names
            .as_ref()
            .filter(|names| names.has(&id))
            .map(|names| names.text(&id))
    })
}

/// The book called `name` in the interface's language.
fn application_book(name: &str) -> Option<&'static opal_bible::BookInfo> {
    let folded = opal_bible::books::fold(name);
    opal_bible::books::BOOKS.iter().find(|book| {
        application_name(book.osis).is_some_and(|known| opal_bible::books::fold(&known) == folded)
    })
}

/// The name `bible`'s book `osis` goes by with `names`: the Bible's own
/// name for it, its name in the interface's language, or its English name,
/// each falling back to the next one Opal has.
#[must_use]
pub fn book_name(bible: &Bible, osis: &str, names: opal_api::BookNames) -> String {
    let english = || opal_bible::books::by_osis(osis).map(|book| book.name.to_owned());
    match names {
        opal_api::BookNames::Bible => bible.book_name(osis),
        opal_api::BookNames::Application => application_name(osis)
            .or_else(english)
            .unwrap_or_else(|| bible.book_name(osis)),
        opal_api::BookNames::English => english().unwrap_or_else(|| bible.book_name(osis)),
    }
}

/// The names `bible`'s book `osis` can be typed as: the Bible's own, then
/// the interface language's, each once.
#[must_use]
pub fn typed_names(bible: &Bible, osis: &str) -> Vec<String> {
    let mut names = vec![bible.book_name(osis)];
    if let Some(local) = application_name(osis).filter(|local| {
        !names
            .iter()
            .any(|n| opal_bible::books::fold(n) == opal_bible::books::fold(local))
    }) {
        names.push(local);
    }
    names
}

/// Passages ending at the end of a chapter (`16-end`, or a later whole
/// chapter) end at the last verse `bible` has there, so they are written
/// in full.
#[must_use]
pub fn ended(passages: Vec<Passage>, bible: &Bible) -> Vec<Passage> {
    passages
        .into_iter()
        .map(|mut passage| {
            if passage.start.verse.is_some()
                && passage.end.verse.is_none()
                && let Some(last) = bible.last_verse(passage.book.osis, passage.end.chapter)
            {
                passage.end = last;
            }
            passage
        })
        .collect()
}

/// A verse's number as shown: with its chapter when `chapter` says, in the
/// style's brackets.
fn verse_number(chapter: u16, verse: u16, style: &VerseStyle, with_chapter: bool) -> String {
    let number = if with_chapter {
        format!("{chapter}{}{verse}", style.separators.verse_mark())
    } else {
        verse.to_string()
    };
    match style.brackets {
        opal_api::VerseBrackets::None => number,
        opal_api::VerseBrackets::Round => format!("({number})"),
        opal_api::VerseBrackets::Square => format!("[{number}]"),
        opal_api::VerseBrackets::Curly => format!("{{{number}}}"),
    }
}

/// Each verse's number as shown, if numbers are: its chapter too where the
/// passage crosses chapters (only where the chapter changes, if the style
/// says).
fn verse_numbers(
    verses: &[opal_bible::PassageVerse<'_>],
    style: &VerseStyle,
) -> Vec<Option<String>> {
    let several_chapters = verses.first().map(|v| v.chapter) != verses.last().map(|v| v.chapter);
    let mut before: Option<u16> = None;
    verses
        .iter()
        .map(|v| {
            let with_chapter =
                several_chapters && (!style.new_chapters_only || before != Some(v.chapter));
            before = Some(v.chapter);
            style
                .numbers
                .then(|| verse_number(v.chapter, v.verse, style, with_chapter))
        })
        .collect()
}

/// A footnote caller for `note`, its letter given when the verses are put
/// on slides (see [`letter_notes`]).
fn caller(note: &str) -> Run {
    let mut run = Run::text("").with_role(&RunRole::Note);
    run.marks.sup = Some(true);
    run.extra.insert(NOTE_KEY.into(), note.into());
    run
}

/// The runs for `range` of a verse's `text`: Jesus' words marked, and a
/// caller after the word each of `notes` (placed in `range`) follows.
fn marked_runs(
    text: &str,
    range: std::ops::Range<usize>,
    wj: &[std::ops::Range<usize>],
    notes: &[(usize, &opal_bible::Note)],
) -> Vec<Run> {
    let mut cuts = vec![range.start, range.end];
    for at in wj
        .iter()
        .flat_map(|r| [r.start, r.end])
        .chain(notes.iter().map(|(at, _)| *at))
    {
        if at > range.start && at < range.end && text.is_char_boundary(at) {
            cuts.push(at);
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut runs = Vec::new();
    for (at, note) in notes.iter().filter(|(at, _)| *at == range.start) {
        let _ = at;
        runs.push(caller(&note.text));
    }
    for pair in cuts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let Some(words) = text.get(a..b) else {
            continue;
        };
        let run = Run::text(words);
        if wj.iter().any(|r| r.start <= a && b <= r.end) {
            runs.push(run.with_role(&RunRole::WordsOfJesus));
        } else {
            runs.push(run);
        }
        for (_, note) in notes.iter().filter(|(at, _)| *at == b) {
            runs.push(caller(&note.text));
        }
    }
    if !runs
        .iter()
        .any(|r| matches!(&r.body, RunBody::Text(t) if !t.is_empty()))
    {
        runs.insert(0, Run::text(""));
    }
    runs
}

/// One verse as a slide of its own: its headings, a line each, then its
/// words, a line for each paragraph and line of poetry its Bible marks in
/// it, indented as the poetry says; its number raised before them (when
/// numbers are shown), Jesus' words marked and its footnotes' callers in
/// place. With `all_marks` off (a second Bible's words under the first's)
/// only Jesus' words are marked: its headings and footnotes would repeat
/// the first's.
fn verse_slide(
    number: Option<&str>,
    verse: &opal_bible::PassageVerse<'_>,
    all_marks: bool,
) -> Slide {
    let text = verse.text;
    let mut lines: Vec<Line> = if all_marks {
        verse
            .headings
            .iter()
            .map(|h| h.text.trim())
            .filter(|h| !h.is_empty())
            .map(|h| Line::Runs(vec![Run::text(h).with_role(&RunRole::Heading)]))
            .collect()
    } else {
        Vec::new()
    };
    let mut pieces = opal_bible::bible::pieces(text, verse.breaks);
    if pieces.is_empty() {
        pieces.push((None, text));
    }
    let ranges: Vec<std::ops::Range<usize>> = pieces
        .iter()
        .map(|(_, words)| {
            let start = words.as_ptr().addr() - text.as_ptr().addr();
            start..start + words.len()
        })
        .collect();
    // Each footnote goes with the piece its word ends, clamped into it.
    let notes: &[opal_bible::Note] = if all_marks { verse.notes } else { &[] };
    let placed: Vec<(usize, usize, &opal_bible::Note)> = notes
        .iter()
        .map(|note| {
            let piece = ranges
                .iter()
                .position(|r| note.at <= r.end)
                .unwrap_or(ranges.len() - 1);
            let r = &ranges[piece];
            (piece, note.at.clamp(r.start, r.end), note)
        })
        .collect();
    for (n, ((kind, _), range)) in pieces.into_iter().zip(ranges).enumerate() {
        let mut runs = Vec::new();
        let indent = kind.map_or(0, opal_bible::BreakKind::indent);
        if indent > 0 {
            runs.push(Run::text(INDENT.repeat(usize::from(indent))));
        }
        let here: Vec<(usize, &opal_bible::Note)> = placed
            .iter()
            .filter(|(piece, _, _)| *piece == n)
            .map(|(_, at, note)| (*at, *note))
            .collect();
        let mut words = marked_runs(text, range, verse.wj, &here);
        if n == 0
            && let Some(number) = number
        {
            let mut raised = Run::text(number);
            raised.marks.sup = Some(true);
            runs.push(raised);
            if let Some(RunBody::Text(first)) = words
                .iter_mut()
                .find(|r| r.role() != Some(RunRole::Note))
                .map(|r| &mut r.body)
            {
                first.insert(0, ' ');
            }
        }
        runs.append(&mut words);
        lines.push(Line::Runs(runs));
    }
    lines
}

/// Whether a verse starts a new line when verses run on: it starts a
/// paragraph or a line of poetry, or (with `all_marks`) has a heading.
fn starts_line(verse: &opal_bible::PassageVerse<'_>, all_marks: bool) -> bool {
    verse.breaks.first().is_some_and(|b| b.at == 0)
        || (all_marks && verse.headings.iter().any(|h| !h.text.trim().is_empty()))
}

/// A footnote's letter: a, b … z, then aa, ab ….
fn note_letter(mut n: usize) -> String {
    let mut letters = String::new();
    loop {
        #[allow(clippy::cast_possible_truncation, reason = "below 26")]
        letters.insert(0, char::from(b'a' + (n % 26) as u8));
        if n < 26 {
            return letters;
        }
        n = n / 26 - 1;
    }
}

/// Letters `slide`'s footnote callers a, b, c… in order and puts their
/// footnotes after its text, a line each: the caller raised, then the
/// footnote's words. Footnote lines it had are taken out first, so a
/// slide can be lettered again after verses are put together.
fn letter_notes(slide: &mut Slide) {
    slide.retain(|line| !is_footnote_line(line));
    let mut notes = Vec::new();
    for run in slide
        .iter_mut()
        .filter_map(|line| match line {
            Line::Runs(runs) => Some(runs),
            _ => None,
        })
        .flatten()
    {
        if run.role() == Some(RunRole::Note) {
            let letter = note_letter(notes.len());
            run.body = RunBody::Text(letter.clone());
            notes.push((letter, run.note().unwrap_or_default().to_owned()));
        }
    }
    for (letter, words) in notes {
        let mut raised = Run::text(letter).with_role(&RunRole::Note);
        raised.marks.sup = Some(true);
        slide.push(Line::Runs(vec![
            raised,
            Run::text(" "),
            Run::text(words).with_role(&RunRole::Footnote),
        ]));
    }
}

/// Verses (each a slide of its own) as one slide: a line each, or, when
/// they run on, one line with a space between them. When they run on, a
/// verse that `starts` says starts a new line does, and so does each line
/// a verse has after its first.
fn join(verses: &[Slide], starts: &[bool], layout: opal_api::VerseLayout) -> Slide {
    let mut joined = join_text(verses, starts, layout);
    letter_notes(&mut joined);
    joined
}

/// [`join`] without the footnotes.
fn join_text(verses: &[Slide], starts: &[bool], layout: opal_api::VerseLayout) -> Slide {
    if layout.lines() {
        return verses
            .iter()
            .flatten()
            .filter(|line| !is_footnote_line(line))
            .cloned()
            .collect();
    }
    let mut lines: Vec<Vec<Run>> = Vec::new();
    for (n, verse) in verses.iter().enumerate() {
        let starts = starts.get(n).copied().unwrap_or(false);
        for (at, line) in verse
            .iter()
            .filter(|line| !is_footnote_line(line))
            .enumerate()
        {
            let Line::Runs(more) = line else {
                continue;
            };
            match lines.last_mut() {
                Some(runs) if at == 0 && !starts => {
                    if !runs.is_empty() {
                        runs.push(Run::text(" "));
                    }
                    runs.extend(more.iter().cloned());
                }
                _ => lines.push(more.clone()),
            }
        }
    }
    lines
        .into_iter()
        .filter(|runs| !runs.is_empty())
        .map(Line::Runs)
        .collect()
}

/// Which of `count` verses or words start a new line, from the indices
/// `marker` keeps for `section` under `key`.
fn kept_starts(
    marker: Option<&serde_json::Value>,
    key: &str,
    section: &str,
    count: usize,
) -> Vec<bool> {
    let mut starts = vec![false; count];
    for at in marker
        .and_then(|m| m.get(key)?.get(section)?.as_array())
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_u64)
    {
        if let Some(start) = usize::try_from(at).ok().and_then(|at| starts.get_mut(at)) {
            *start = true;
        }
    }
    starts
}

/// The indices of `starts` that are set, as the marker keeps them.
fn starts_json(starts: &[bool]) -> serde_json::Value {
    starts
        .iter()
        .enumerate()
        .filter(|(_, start)| **start)
        .map(|(at, _)| serde_json::Value::from(at))
        .collect::<Vec<_>>()
        .into()
}

/// The language tags for the first Bible and the second: each Bible's own
/// (`und` when it doesn't say), the second's made distinct with its short
/// name when they are the same.
fn languages(first: &Bible, second: &Bible) -> (LanguageTag, LanguageTag) {
    let tag = |bible: &Bible| {
        bible
            .info
            .language
            .as_deref()
            .map(LanguageTag::from)
            .filter(LanguageTag::is_valid)
            .unwrap_or_else(|| LanguageTag::from("und"))
    };
    let one = tag(first);
    let two = tag(second);
    if !one.matches(&two) {
        return (one, two);
    }
    let short: String = second
        .info
        .abbreviation
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    let short = if short.len() >= 2 {
        short
    } else {
        "second".to_owned()
    };
    (one, LanguageTag::from(format!("{two}-{short}").as_str()))
}

/// A verse (a slide of lines of runs) cut into words, each a slide of its
/// own, for verses that run on and may carry on onto the next slide, with
/// whether each starts a new line: the first word of each of the verse's
/// lines after its first, and its first word when `starts`. The verse's
/// number, a line's indent and its headings stay with the word after
/// them, a footnote's caller with the word before it, and a word split
/// between runs (where Jesus' words end) stays whole.
fn words(verse: &Slide, starts: bool) -> Vec<(Slide, bool)> {
    let mut pieces: Vec<(Vec<Line>, Vec<Run>, bool)> = Vec::new();
    // A number or indent waiting for the word after it, and headings.
    let mut held: Vec<Run> = Vec::new();
    let mut headings: Vec<Line> = Vec::new();
    for (at, line) in verse.iter().enumerate() {
        if is_footnote_line(line) {
            continue;
        }
        if is_heading_line(line) {
            headings.push(line.clone());
            continue;
        }
        let Line::Runs(runs) = line else {
            continue;
        };
        let mut new_line = if at == 0 { starts } else { true };
        // Whether the last run ended inside a word.
        let mut open_word = false;
        for run in runs {
            if run.role() == Some(RunRole::Note) {
                match pieces.last_mut() {
                    Some((_, words, _)) if held.is_empty() && headings.is_empty() => {
                        words.push(run.clone());
                    }
                    _ => held.push(run.clone()),
                }
                continue;
            }
            let RunBody::Text(text) = &run.body else {
                continue;
            };
            if run.marks.sup == Some(true) || (!text.is_empty() && text.trim().is_empty()) {
                held.push(run.clone());
                open_word = false;
                continue;
            }
            let glued = !text.starts_with(char::is_whitespace);
            for (n, word) in text.split_whitespace().enumerate() {
                let mut words = run.clone();
                if n == 0
                    && glued
                    && open_word
                    && held.is_empty()
                    && headings.is_empty()
                    && let Some((_, runs, _)) = pieces.last_mut()
                {
                    words.body = RunBody::Text(word.to_owned());
                    runs.push(words);
                    continue;
                }
                let mut piece = std::mem::take(&mut held);
                // After a number, a space; between words, `join` adds one.
                let numbered = piece.iter().any(|r| r.marks.sup == Some(true));
                words.body = RunBody::Text(if numbered {
                    format!(" {word}")
                } else {
                    word.to_owned()
                });
                piece.push(words);
                let above = std::mem::take(&mut headings);
                let starts = std::mem::take(&mut new_line) || !above.is_empty();
                pieces.push((above, piece, starts));
            }
            open_word = !text.trim().is_empty() && !text.ends_with(char::is_whitespace);
        }
    }
    if !held.is_empty() || !headings.is_empty() {
        let starts = !headings.is_empty();
        pieces.push((headings, held, starts));
    }
    pieces
        .into_iter()
        .map(|(mut above, runs, starts)| {
            if !runs.is_empty() {
                above.push(Line::Runs(runs));
            }
            (above, starts)
        })
        .collect()
}

/// The passages' verses as a slides item, laid out as `style` says: a
/// verse a slide, or as many as fit (which [`fit_verses`] does once the
/// theme is known). With `second` (a Bible and its id), its words for the
/// same verses come under the first's, and the verses go on slides whole.
/// `None` when the first Bible has none of the verses.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "each passage's verses, then the item"
)]
pub fn passage_item(
    bible: &Bible,
    bible_id: &str,
    passages: &[Passage],
    style: &VerseStyle,
    second: Option<(&Bible, &str)>,
) -> Option<Item> {
    let fit = style.layout != opal_api::VerseLayout::VersePerSlide;
    let per_slide = 1;
    // Running on across slides needs words to measure, so only one Bible.
    let by_words = style.layout == opal_api::VerseLayout::Continuous && second.is_none();
    let mut sections = Vec::new();
    let mut translated: BTreeMap<SectionId, SectionText> = BTreeMap::new();
    let mut starts = serde_json::Map::new();
    let mut line_starts = serde_json::Map::new();
    let mut line_starts_under = serde_json::Map::new();
    for (n, passage) in passages.iter().enumerate() {
        let verses = bible.verses(passage);
        if verses.is_empty() {
            continue;
        }
        let numbers = verse_numbers(&verses, style);
        let id = SectionId::from(format!("p{}", n + 1).as_str());
        // Where each verse is, for the rows that list the slides.
        let places: Vec<String> = verses
            .iter()
            .map(|v| format!("{}{}{}", v.chapter, style.separators.verse_mark(), v.verse))
            .collect();
        let mut own: Vec<Slide> = verses
            .iter()
            .zip(&numbers)
            .map(|(v, number)| verse_slide(number.as_deref(), v, true))
            .collect();
        let mut own_starts: Vec<bool> = verses.iter().map(|v| starts_line(v, true)).collect();
        let mut places = places;
        if by_words {
            let (pieces, at): (Vec<(Slide, bool)>, Vec<String>) = own
                .iter()
                .zip(&own_starts)
                .zip(&places)
                .flat_map(|((verse, starts), place)| {
                    words(verse, *starts)
                        .into_iter()
                        .map(move |piece| (piece, place.clone()))
                })
                .unzip();
            (own, own_starts) = pieces.into_iter().unzip();
            places = at;
        }
        if fit && own_starts.contains(&true) {
            line_starts.insert(id.to_string(), starts_json(&own_starts));
        }
        starts.insert(
            id.to_string(),
            places
                .iter()
                .step_by(per_slide)
                .cloned()
                .collect::<Vec<_>>()
                .into(),
        );
        let slides: Vec<Slide> = own
            .chunks(per_slide)
            .map(|chunk| join(chunk, &[], style.layout))
            .collect();
        if let Some((other, _)) = second {
            let theirs: HashMap<(u16, u16), opal_bible::PassageVerse<'_>> = other
                .verses(passage)
                .into_iter()
                .map(|v| ((v.chapter, v.verse), v))
                .collect();
            // A verse the second Bible doesn't have is left out under the
            // first's.
            let under: Vec<Slide> = verses
                .iter()
                .zip(&numbers)
                .map(|(v, number)| {
                    theirs
                        .get(&(v.chapter, v.verse))
                        .map_or_else(Vec::new, |their| {
                            verse_slide(number.as_deref(), their, false)
                        })
                })
                .collect();
            let under_starts: Vec<bool> = verses
                .iter()
                .map(|v| {
                    theirs
                        .get(&(v.chapter, v.verse))
                        .is_some_and(|their| starts_line(their, false))
                })
                .collect();
            if fit && under_starts.contains(&true) {
                line_starts_under.insert(id.to_string(), starts_json(&under_starts));
            }
            translated.insert(
                id.clone(),
                SectionText {
                    slides: under
                        .chunks(per_slide)
                        .map(|chunk| join(chunk, &[], style.layout))
                        .collect(),
                    extra: opal_model::Extra::new(),
                },
            );
        }
        sections.push(Section {
            id,
            section_type: SectionType::Other,
            label: Some(passage.written(
                &style.book_name(bible, passage.book.osis),
                &style.separators,
            )),
            slides,
            extra: opal_model::Extra::new(),
        });
    }
    if sections.is_empty() {
        return None;
    }
    let mut item = assemble(
        bible, bible_id, passages, style, second, sections, translated,
    );
    if let Some(marker) = item.metadata.get_mut(&MetadataKey::new(PASSAGE_KEY)) {
        marker[STARTS_KEY] = serde_json::Value::Object(starts);
        if fit {
            let layout = if style.layout == opal_api::VerseLayout::Continuous && !by_words {
                opal_api::VerseLayout::ContinuousWholeVerses
            } else {
                style.layout
            };
            marker[FIT_KEY] = serde_json::json!(layout.name());
            if !line_starts.is_empty() {
                marker[LINE_STARTS_KEY] = serde_json::Value::Object(line_starts);
            }
            if !line_starts_under.is_empty() {
                marker[LINE_STARTS_UNDER_KEY] = serde_json::Value::Object(line_starts_under);
            }
        }
    }
    Some(item)
}

/// Where each slide of passage `item`'s section `section` starts (`3:16`),
/// or nothing when it isn't a passage or doesn't say.
#[must_use]
pub fn slide_starts(item: &Item, section: &str) -> Vec<String> {
    item.metadata
        .get(&MetadataKey::new(PASSAGE_KEY))
        .and_then(|marker| marker.get(STARTS_KEY)?.get(section)?.as_array())
        .map_or_default(|starts| {
            starts
                .iter()
                .filter_map(|start| start.as_str().map(str::to_owned))
                .collect()
        })
}

/// Whether `item` is a passage whose verses are still to be put together
/// as they fit.
#[must_use]
pub fn needs_fitting(item: &Item) -> bool {
    item.metadata
        .get(&MetadataKey::new(PASSAGE_KEY))
        .is_some_and(|marker| marker.get(FIT_KEY).is_some())
}

/// Takes out of `item`'s marker which verses start new lines: it matters
/// only until they are fitted.
fn take_line_starts(item: &mut Item) -> Option<serde_json::Value> {
    let marker = item
        .metadata
        .get_mut(&MetadataKey::new(PASSAGE_KEY))?
        .as_object_mut()?;
    let mut kept = serde_json::Map::new();
    for field in [LINE_STARTS_KEY, LINE_STARTS_UNDER_KEY] {
        if let Some(value) = marker.remove(field) {
            kept.insert(field.to_owned(), value);
        }
    }
    Some(serde_json::Value::Object(kept))
}

/// Puts each section's verses (a slide each, from [`passage_item`] with 0
/// verses on a slide) together on as few slides as fit, never splitting a
/// verse. `measure` answers, for an item whose sections each have one
/// slide, whether each of those slides fits at its theme's size, or
/// `None` when it can't tell; then the verses go [`UNMEASURED`] to a slide.
#[allow(
    clippy::too_many_lines,
    reason = "each section's verses and the second Bible's under them"
)]
pub fn fit_verses(item: &mut Item, mut measure: impl FnMut(&Item) -> Option<Vec<bool>>) {
    let key = MetadataKey::new(PASSAGE_KEY);
    let Some(layout) = item
        .metadata
        .get_mut(&key)
        .and_then(|marker| marker.as_object_mut()?.remove(FIT_KEY))
    else {
        return;
    };
    let layout = layout
        .as_str()
        .and_then(opal_api::VerseLayout::named)
        .unwrap_or_default();
    let kept = take_line_starts(item);
    let probe_base = item.clone();
    let Body::Slides { content, .. } = &mut item.body else {
        return;
    };
    // Where each slide starts, from where each verse is.
    let mut starts = serde_json::Map::new();
    let mut measured = true;
    for at in 0..content.sections.len() {
        let id = content.sections[at].id.clone();
        let verses = std::mem::take(&mut content.sections[at].slides);
        let own_starts = kept_starts(kept.as_ref(), LINE_STARTS_KEY, id.as_str(), verses.len());
        let under: Vec<(LanguageTag, Vec<Slide>)> = content
            .translations
            .iter_mut()
            .filter_map(|(tag, texts)| {
                let text = texts.get_mut(&id)?;
                Some((tag.clone(), std::mem::take(&mut text.slides)))
            })
            .collect();
        let under_starts = kept_starts(
            kept.as_ref(),
            LINE_STARTS_UNDER_KEY,
            id.as_str(),
            under.first().map_or(0, |(_, theirs)| theirs.len()),
        );
        // Where each slide's verses start, and how many it takes.
        let mut groups: Vec<(usize, usize)> = Vec::new();
        let mut start = 0;
        while start < verses.len() {
            let left = verses.len() - start;
            let fitted = if measured {
                most_that_fit(
                    &probe_base,
                    (&verses, &own_starts),
                    (&under, &under_starts),
                    start,
                    layout,
                    &mut measure,
                )
            } else {
                None
            };
            measured = fitted.is_some();
            let take = fitted.unwrap_or(UNMEASURED);
            let take = take.clamp(1, left);
            groups.push((start, take));
            start += take;
        }
        content.sections[at].slides = groups
            .iter()
            .map(|&(from, count)| {
                join(
                    &verses[from..from + count],
                    &own_starts[from..from + count],
                    layout,
                )
            })
            .collect();
        let places = slide_starts(&probe_base, id.as_str());
        if places.len() == verses.len() {
            starts.insert(
                id.to_string(),
                groups
                    .iter()
                    .map(|&(from, _)| places[from].clone())
                    .collect::<Vec<_>>()
                    .into(),
            );
        }
        for (tag, theirs) in under {
            if let Some(text) = content
                .translations
                .get_mut(&tag)
                .and_then(|texts| texts.get_mut(&id))
            {
                text.slides = groups
                    .iter()
                    .map(|&(from, count)| {
                        let range = from.min(theirs.len())..(from + count).min(theirs.len());
                        join(
                            &theirs[range.clone()],
                            under_starts.get(range).unwrap_or_default(),
                            layout,
                        )
                    })
                    .collect();
            }
        }
    }
    if let Some(marker) = item.metadata.get_mut(&key) {
        marker[STARTS_KEY] = serde_json::Value::Object(starts);
    }
}

/// How many of `verses` from `start` fit on one slide (at least one), by
/// measuring items made from `base` whose sections are the slides tried:
/// a few at first, and more only when all of those fit. `None` when the
/// measure can't tell.
fn most_that_fit(
    base: &Item,
    verses: (&[Slide], &[bool]),
    under: (&[(LanguageTag, Vec<Slide>)], &[bool]),
    start: usize,
    layout: opal_api::VerseLayout,
    measure: &mut impl FnMut(&Item) -> Option<Vec<bool>>,
) -> Option<usize> {
    let (most, first) = if layout == opal_api::VerseLayout::Continuous {
        (MOST_WORDS_ON_A_SLIDE, FIRST_WORDS_TRIED)
    } else {
        (MOST_ON_A_SLIDE, FIRST_TRIED)
    };
    let most = (verses.0.len() - start).min(most);
    let mut tried = 0;
    let mut batch = first.min(most);
    loop {
        let counts: Vec<usize> = (tried + 1..=batch).collect();
        let probe = probe(base, verses, under, start, &counts, layout);
        let fits = measure(&probe)?;
        if let Some(first_over) = counts
            .iter()
            .zip(&fits)
            .find(|(_, fits)| !**fits)
            .map(|(count, _)| *count)
        {
            return Some((first_over - 1).max(1));
        }
        if fits.len() < counts.len() {
            return None;
        }
        if batch == most {
            return Some(most);
        }
        tried = batch;
        batch = most;
    }
}

/// An item like `base` whose sections are the slides tried: `counts`
/// verses from `start`, each a section of one slide, with the second
/// Bible's words under them. Each list of slides comes with which of them
/// start a new line.
fn probe(
    base: &Item,
    (verses, starts): (&[Slide], &[bool]),
    (under, under_starts): (&[(LanguageTag, Vec<Slide>)], &[bool]),
    start: usize,
    counts: &[usize],
    layout: opal_api::VerseLayout,
) -> Item {
    let mut probe = base.clone();
    if let Body::Slides { content, .. } = &mut probe.body {
        let label = content
            .sections
            .first()
            .and_then(|section| section.label.clone());
        content.sections = counts
            .iter()
            .map(|&count| Section {
                id: SectionId::from(format!("t{count}").as_str()),
                section_type: SectionType::Other,
                label: label.clone(),
                slides: vec![join(
                    &verses[start..start + count],
                    &starts[start..start + count],
                    layout,
                )],
                extra: opal_model::Extra::new(),
            })
            .collect();
        content.translations = under
            .iter()
            .map(|(tag, theirs)| {
                let texts = counts
                    .iter()
                    .map(|&count| {
                        let end = (start + count).min(theirs.len());
                        let range = start.min(end)..end;
                        (
                            SectionId::from(format!("t{count}").as_str()),
                            SectionText {
                                slides: vec![join(
                                    &theirs[range.clone()],
                                    under_starts.get(range).unwrap_or_default(),
                                    layout,
                                )],
                                extra: opal_model::Extra::new(),
                            },
                        )
                    })
                    .collect();
                (tag.clone(), texts)
            })
            .collect();
    }
    probe
}

/// The item for a passage's sections (and the second Bible's words for
/// them): its title, copyright and languages.
fn assemble(
    bible: &Bible,
    bible_id: &str,
    passages: &[Passage],
    style: &VerseStyle,
    second: Option<(&Bible, &str)>,
    sections: Vec<Section>,
    translated: BTreeMap<SectionId, SectionText>,
) -> Item {
    let reference = style.reference(passages, bible);
    let names: Vec<&str> = std::iter::once(bible)
        .chain(second.map(|(other, _)| other))
        .map(|b| b.info.abbreviation.as_str())
        .filter(|name| !name.is_empty())
        .collect();
    let title = if names.is_empty() {
        reference.clone()
    } else {
        format!("{reference} ({})", names.join(", "))
    };
    let copyrights: Vec<&str> = std::iter::once(bible)
        .chain(second.map(|(other, _)| other))
        .filter_map(|b| b.info.copyright.as_deref())
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect();
    let attributions: Vec<&str> = std::iter::once(bible)
        .chain(second.map(|(other, _)| other))
        .filter_map(|b| b.info.attribution.as_deref())
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .collect();
    let mut core = opal_model::Extra::new();
    if !copyrights.is_empty() {
        core.insert("copyright".into(), copyrights.join(" / ").into());
    }
    if !attributions.is_empty() {
        core.insert("attribution".into(), attributions.join(" / ").into());
    }
    let mut content = LyricContent {
        sections,
        ..LyricContent::default()
    };
    if let Some((other, _)) = second {
        let (one, two) = languages(bible, other);
        content.language = Some(one.clone());
        content.translations.insert(two.clone(), translated);
        content.variations.push(Variation {
            id: VariationId::from("default"),
            name: "Default".into(),
            order: None,
            overrides: BTreeMap::new(),
            key: None,
            languages: vec![one, two],
            extra: opal_model::Extra::new(),
        });
    }
    let mut item = Item::new(ItemId::generate(), title, Body::Slides { core, content });
    // The reference and the Bible's names, for the footer.
    let mut marker = serde_json::json!({
        "bible": bible_id,
        "reference": reference,
        "bibleName": bible.info.name,
        "abbreviation": bible.info.abbreviation,
    });
    if let Some((_, second_id)) = second {
        marker["second"] = serde_json::json!(second_id);
    }
    item.metadata.insert(MetadataKey::new(PASSAGE_KEY), marker);
    item
}

/// The words of the sample passage theme previews show (Mark 12:28–31
/// in the Berean Standard Bible), in the interface's language: a section
/// heading before verse 28, Jesus' words in verses 29 to 31 and a footnote
/// in each of verses 30 and 31.
#[derive(Debug, Clone, Default)]
pub struct SampleWords {
    /// The book's name.
    pub book: String,
    /// The heading before verse 28.
    pub heading: String,
    /// Verse 28.
    pub verse_28: String,
    /// Verse 29's narration, before Jesus' words.
    pub verse_29_narration: String,
    /// Verse 29's words of Jesus.
    pub verse_29: String,
    /// Verse 30, all words of Jesus; its footnote at the end.
    pub verse_30: String,
    /// Verse 31 up to its footnote, all words of Jesus.
    pub verse_31: String,
    /// Verse 31 after its footnote.
    pub verse_31_more: String,
    /// Verse 30's footnote.
    pub note_30: String,
    /// Verse 31's footnote.
    pub note_31: String,
    /// The Bible's name, abbreviation and attribution.
    pub bible: (String, String, String),
}

/// The sample passage as a passage item, made as passages go live: a
/// verse a slide, or with `together` verses 29 to 31 on one slide, under
/// the heading.
#[must_use]
pub fn sample_passage(words: &SampleWords, together: bool) -> Option<Item> {
    use opal_bible::{BibleInfo, Book, Chapter, Heading, Note, Verse};
    let jesus = |number: u16, text: String, note: Option<&str>| {
        let end = text.len();
        Verse {
            wj: std::iter::once(0..end).collect(),
            notes: note
                .map(|n| Note {
                    at: end,
                    text: n.to_owned(),
                })
                .into_iter()
                .collect(),
            ..Verse::new(number, text)
        }
    };
    let narration = format!("{} ", words.verse_29_narration.trim());
    let verse_29 = format!("{narration}{}", words.verse_29.trim());
    let verse_31 = format!("{} {}", words.verse_31.trim(), words.verse_31_more.trim());
    let verses = vec![
        Verse {
            headings: vec![Heading::new("s1", words.heading.trim())],
            ..Verse::new(28, words.verse_28.trim())
        },
        Verse {
            wj: std::iter::once(narration.len()..verse_29.len()).collect(),
            ..Verse::new(29, verse_29.clone())
        },
        jesus(30, words.verse_30.trim().to_owned(), Some(&words.note_30)),
        Verse {
            notes: vec![Note {
                at: words.verse_31.trim().len(),
                text: words.note_31.clone(),
            }],
            ..jesus(31, verse_31, None)
        },
    ];
    let (name, abbreviation, attribution) = words.bible.clone();
    let mut bible = Bible {
        info: BibleInfo {
            name,
            abbreviation,
            attribution: Some(attribution),
            ..BibleInfo::default()
        },
        books: vec![Book {
            id: "Mark".into(),
            name: words.book.clone(),
            chapters: vec![Chapter { number: 12, verses }],
        }],
    };
    // On one slide, verse 28 would leave no room: the heading goes with
    // verse 29 there, so the slide shows a heading, Jesus' words and
    // footnotes.
    let passages = if together {
        let mut verses = std::mem::take(&mut bible.books[0].chapters[0].verses);
        let heading = std::mem::take(&mut verses[0].headings);
        verses.remove(0);
        verses[0].headings = heading;
        bible.books[0].chapters[0].verses = verses;
        opal_bible::parse("Mark 12:29-31").ok()?
    } else {
        opal_bible::parse("Mark 12:28-31").ok()?
    };
    let style = VerseStyle {
        layout: if together {
            opal_api::VerseLayout::ContinuousWholeVerses
        } else {
            opal_api::VerseLayout::VersePerSlide
        },
        ..VerseStyle::numbered(true)
    };
    let mut item = passage_item(&bible, "sample", &passages, &style, None)?;
    // Together, every verse fits.
    fit_verses(&mut item, |probe| match &probe.body {
        Body::Slides { content, .. } => Some(vec![true; content.sections.len()]),
        _ => None,
    });
    Some(item)
}

/// The verses `passages` take from `bible` (the library's Bible `id`), with
/// the Bible's details, to carry in a service entry.
#[must_use]
pub fn carry(id: &str, bible: &Bible, passages: &[Passage]) -> opal_model::service::CarriedBible {
    use opal_model::service::{CarriedBible, CarriedBook, CarriedChapter, CarriedVerse};
    let mut books: Vec<CarriedBook> = Vec::new();
    for passage in passages {
        let Some(book) = bible.book(passage.book.osis) else {
            continue;
        };
        for verse in bible.verses(passage) {
            if books.last().is_none_or(|b| b.id != book.id) {
                books.push(CarriedBook {
                    id: book.id.clone(),
                    name: book.name.clone(),
                    ..CarriedBook::default()
                });
            }
            let Some(carried) = books.last_mut() else {
                continue;
            };
            if carried
                .chapters
                .last()
                .is_none_or(|c| c.number != verse.chapter)
            {
                carried.chapters.push(CarriedChapter {
                    number: verse.chapter,
                    ..CarriedChapter::default()
                });
            }
            if let Some(chapter) = carried.chapters.last_mut()
                && !chapter.verses.iter().any(|v| v.number == verse.verse)
            {
                chapter.verses.push(CarriedVerse {
                    number: verse.verse,
                    text: verse.text.to_owned(),
                    breaks: opal_bible::bible::breaks_to_file(verse.text, verse.breaks),
                    wj: opal_bible::bible::wj_to_file(verse.text, verse.wj),
                    headings: verse
                        .headings
                        .iter()
                        .map(|h| (h.kind.clone(), h.text.clone()))
                        .collect(),
                    notes: opal_bible::bible::notes_to_file(verse.text, verse.notes),
                    ..CarriedVerse::default()
                });
            }
        }
    }
    let info = match serde_json::to_value(&bible.info) {
        Ok(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    };
    CarriedBible {
        bible: id.to_owned(),
        info,
        books,
        ..CarriedBible::default()
    }
}

/// Whether two sets of carried words are the same: the same verses, words
/// and Bible details that slides show (name, short name, copyright,
/// licence).
#[must_use]
pub fn same_words(
    kept: &[opal_model::service::CarriedBible],
    fresh: &[opal_model::service::CarriedBible],
) -> bool {
    let shown = |c: &opal_model::service::CarriedBible| {
        let field = |name: &str| c.info.get(name).cloned();
        (
            c.bible.clone(),
            ["name", "abbreviation", "attribution", "copyright"].map(field),
            c.books
                .iter()
                .map(|book| {
                    (
                        book.id.clone(),
                        book.chapters
                            .iter()
                            .map(|chapter| {
                                (
                                    chapter.number,
                                    chapter
                                        .verses
                                        .iter()
                                        .map(|v| {
                                            (
                                                v.number,
                                                v.text.clone(),
                                                v.breaks.clone(),
                                                (v.wj.clone(), v.headings.clone(), v.notes.clone()),
                                            )
                                        })
                                        .collect::<Vec<_>>(),
                                )
                            })
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>(),
        )
    };
    kept.len() == fresh.len() && kept.iter().zip(fresh).all(|(a, b)| shown(a) == shown(b))
}

/// Carried words as a Bible holding only those verses, to show a passage
/// on a computer without its Bible.
#[must_use]
pub fn carried_bible(carried: &opal_model::service::CarriedBible) -> Bible {
    let info =
        serde_json::from_value(serde_json::Value::Object(carried.info.clone())).unwrap_or_default();
    Bible {
        info,
        books: carried
            .books
            .iter()
            .map(|book| opal_bible::Book {
                id: book.id.clone(),
                name: book.name.clone(),
                chapters: book
                    .chapters
                    .iter()
                    .map(|chapter| opal_bible::Chapter {
                        number: chapter.number,
                        verses: chapter
                            .verses
                            .iter()
                            .map(|verse| opal_bible::Verse {
                                breaks: opal_bible::bible::breaks_from_file(
                                    &verse.text,
                                    &verse.breaks,
                                ),
                                wj: opal_bible::bible::wj_from_file(&verse.text, &verse.wj),
                                headings: verse
                                    .headings
                                    .iter()
                                    .map(|(kind, text)| opal_bible::Heading::new(kind, text))
                                    .collect(),
                                notes: opal_bible::bible::notes_from_file(
                                    &verse.text,
                                    &verse.notes,
                                ),
                                ..opal_bible::Verse::new(verse.number, verse.text.clone())
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opal_bible::{BibleInfo, Book, Chapter, Verse};

    fn bible() -> Bible {
        let chapter = |number: u16| Chapter {
            number,
            verses: (1..=5)
                .map(|v| Verse::new(v, format!("Words of {number}:{v}.")))
                .collect(),
        };
        Bible {
            info: BibleInfo {
                name: "Sample".into(),
                abbreviation: "SMP".into(),
                copyright: Some("Public domain".into()),
                ..BibleInfo::default()
            },
            books: vec![Book {
                id: "John".into(),
                name: "Jean".into(),
                chapters: vec![chapter(3), chapter(4)],
            }],
        }
    }

    #[test]
    fn verses_can_run_on_with_bracketed_numbers() {
        let passages = opal_bible::parse("John 3:2-3").unwrap();
        let style = VerseStyle {
            numbers: true,
            brackets: opal_api::VerseBrackets::Round,
            layout: opal_api::VerseLayout::ContinuousWholeVerses,
            ..VerseStyle::numbered(true)
        };
        let item = all_fit(passage_item(&bible(), "smp", &passages, &style, None).unwrap());
        let Body::Slides { content, .. } = &item.body else {
            panic!("a passage is slides");
        };
        let slide = &content.sections[0].slides[0];
        assert_eq!(slide.len(), 1, "both verses run on as one line");
        let text = slide[0].plain_text();
        assert_eq!(text, "(2) Words of 3:2. (3) Words of 3:3.");
    }

    #[test]
    fn verses_become_slides_with_their_numbers() {
        let passages = opal_bible::parse("John 3:1-3, 5").unwrap();
        let item = passage_item(
            &bible(),
            "smp",
            &passages,
            &VerseStyle::numbered(true),
            None,
        )
        .unwrap();
        assert_eq!(item.title, "Jean 3:1–3, 5 (SMP)");
        assert!(is_passage(&item));
        let Body::Slides { core, content } = &item.body else {
            panic!("a slides item")
        };
        assert_eq!(core["copyright"], "Public domain");
        assert_eq!(content.sections.len(), 2);
        assert_eq!(content.sections[0].label.as_deref(), Some("Jean 3:1–3"));
        // Three verses, a slide each.
        assert_eq!(content.sections[0].slides.len(), 3);
        let first = &content.sections[0].slides[0][0];
        assert_eq!(first.plain_text(), "1 Words of 3:1.");
    }

    fn second(language: Option<&str>, abbreviation: &str) -> Bible {
        let mut other = bible();
        other.info.language = language.map(str::to_owned);
        other.info.abbreviation = abbreviation.into();
        other.info.copyright = Some("Also public domain".into());
        for chapter in &mut other.books[0].chapters {
            // A verse missing from the second Bible is left out under it.
            chapter.verses.retain(|v| v.number != 2);
            for verse in &mut chapter.verses {
                verse.text = format!("Paroles {}", verse.number);
            }
        }
        other
    }

    #[test]
    fn a_second_bible_goes_under_the_first() {
        let mut first = bible();
        first.info.language = Some("en".into());
        let passages = opal_bible::parse("John 3:1-3").unwrap();
        let french = second(Some("fr"), "LSG");
        let item = passage_item(
            &first,
            "smp",
            &passages,
            &VerseStyle::numbered(false),
            Some((&french, "lsg")),
        )
        .unwrap();
        assert_eq!(item.title, "Jean 3:1–3 (SMP, LSG)");
        let Body::Slides { core, content } = &item.body else {
            panic!("a slides item")
        };
        assert_eq!(core["copyright"], "Public domain / Also public domain");
        assert_eq!(
            content
                .language
                .as_ref()
                .map(ToString::to_string)
                .as_deref(),
            Some("en")
        );
        let langs: Vec<String> = content.variations[0]
            .languages
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(langs, ["en", "fr"]);
        let under = &content.translations[&LanguageTag::from("fr")][&SectionId::from("p1")];
        let lines: Vec<String> = under.slides[0].iter().map(Line::plain_text).collect();
        assert_eq!(lines, ["Paroles 1"]);
        // Shown live, each slide has both.
        let resolved = item.resolve(None, None).unwrap();
        let slide = &resolved.slides[0];
        assert_eq!(slide.primary.lines[0].plain_text(), "Words of 3:1.");
        assert_eq!(
            slide.secondary.as_ref().unwrap().lines[0].plain_text(),
            "Paroles 1"
        );
        assert_eq!(
            item.metadata[&MetadataKey::new(PASSAGE_KEY)]["second"],
            "lsg"
        );
    }

    #[test]
    fn two_bibles_in_one_language_are_told_apart() {
        let mut first = bible();
        first.info.language = Some("en".into());
        let (one, two) = languages(&first, &second(Some("en"), "WEB"));
        assert_eq!(one.to_string(), "en");
        assert_eq!(two.to_string(), "en-web");
        assert!(two.is_valid());
        let (_, unnamed) = languages(&first, &second(Some("en"), ""));
        assert_eq!(unnamed.to_string(), "en-second");
        let (none, other) = languages(&bible(), &second(None, "X1"));
        assert_eq!(
            (none.to_string(), other.to_string()),
            ("und".into(), "und-x1".into())
        );
    }

    #[test]
    fn verses_across_chapters_name_their_chapter() {
        let passages = opal_bible::parse("John 3:5-4:1").unwrap();
        let item = passage_item(
            &bible(),
            "smp",
            &passages,
            &VerseStyle::numbered(true),
            None,
        )
        .unwrap();
        let Body::Slides { content, .. } = &item.body else {
            panic!("a slides item")
        };
        assert_eq!(
            content.sections[0].slides[1][0].plain_text(),
            "4:1 Words of 4:1."
        );
        assert!(
            passage_item(
                &bible(),
                "smp",
                &opal_bible::parse("Rom 1").unwrap(),
                &VerseStyle::numbered(true),
                None
            )
            .is_none()
        );
    }

    /// Each slide's lines, as plain text.
    fn slide_texts(item: &Item) -> Vec<Vec<String>> {
        let Body::Slides { content, .. } = &item.body else {
            panic!("a slides item")
        };
        content
            .sections
            .iter()
            .flat_map(|section| &section.slides)
            .map(|slide| slide.iter().map(Line::plain_text).collect())
            .collect()
    }

    /// Numbered verses, each on a line, as many as fit.
    fn lines() -> VerseStyle {
        VerseStyle {
            layout: opal_api::VerseLayout::VersePerLine,
            ..VerseStyle::numbered(true)
        }
    }

    /// `item` fitted to slides that hold everything.
    /// John 3 with marks: a heading before verse 2, Jesus' words and a
    /// footnote in verse 2 and a footnote in verse 3.
    fn annotated() -> Bible {
        let mut bible = bible();
        let verses = &mut bible.books[0].chapters[0].verses;
        let text = "He said, \u{2018}Love the Lord.\u{2019} Then he went.";
        let start = text.find('\u{2018}').unwrap();
        let end = text.find(" Then").unwrap();
        verses[1] = Verse {
            headings: vec![opal_bible::Heading::new("s1", "The Answer")],
            wj: std::iter::once(start..end).collect(),
            notes: vec![opal_bible::Note {
                at: text.find('\u{2019}').unwrap(),
                text: "Or above".into(),
            }],
            ..Verse::new(2, text)
        };
        verses[2].notes = vec![opal_bible::Note {
            at: 5,
            text: "Some say".into(),
        }];
        bible
    }

    fn roles(line: &Line) -> Vec<(String, Option<RunRole>)> {
        let Line::Runs(runs) = line else {
            return Vec::new();
        };
        runs.iter()
            .map(|r| match &r.body {
                RunBody::Text(t) => (t.clone(), r.role()),
                _ => (String::new(), r.role()),
            })
            .collect()
    }

    #[test]
    fn a_verse_keeps_its_heading_jesus_words_and_footnotes() {
        let passages = opal_bible::parse("John 3:2").unwrap();
        let item = passage_item(
            &annotated(),
            "smp",
            &passages,
            &VerseStyle::numbered(true),
            None,
        )
        .unwrap();
        let Body::Slides { content, .. } = &item.body else {
            panic!("a passage is slides");
        };
        let slide = &content.sections[0].slides[0];
        assert_eq!(slide.len(), 3, "heading, words, footnote: {slide:?}");
        assert_eq!(
            roles(&slide[0]),
            [("The Answer".to_owned(), Some(RunRole::Heading))]
        );
        assert_eq!(
            roles(&slide[1]),
            [
                ("2".to_owned(), None),
                (" He said, ".to_owned(), None),
                (
                    "\u{2018}Love the Lord.".to_owned(),
                    Some(RunRole::WordsOfJesus)
                ),
                ("a".to_owned(), Some(RunRole::Note)),
                ("\u{2019}".to_owned(), Some(RunRole::WordsOfJesus)),
                (" Then he went.".to_owned(), None),
            ]
        );
        assert_eq!(
            roles(&slide[2]),
            [
                ("a".to_owned(), Some(RunRole::Note)),
                (" ".to_owned(), None),
                ("Or above".to_owned(), Some(RunRole::Footnote)),
            ]
        );
    }

    #[test]
    fn footnote_letters_restart_on_each_slide_and_follow_the_words() {
        let passages = opal_bible::parse("John 3:1-3").unwrap();
        let style = VerseStyle {
            layout: opal_api::VerseLayout::ContinuousWholeVerses,
            ..VerseStyle::numbered(true)
        };
        let item = all_fit(passage_item(&annotated(), "smp", &passages, &style, None).unwrap());
        let Body::Slides { content, .. } = &item.body else {
            panic!("a passage is slides");
        };
        let slide = &content.sections[0].slides[0];
        let texts: Vec<String> = slide.iter().map(Line::plain_text).collect();
        assert_eq!(
            texts,
            [
                "1 Words of 3:1.",
                "The Answer",
                "2 He said, \u{2018}Love the Lord.a\u{2019} Then he went. 3 Wordsb of 3:3.",
                "a Or above",
                "b Some say",
            ],
            "the heading starts a new line; the footnotes come last"
        );

        // Fitted two to a slide, the second slide's footnote is a again.
        let mut item = passage_item(&annotated(), "smp", &passages, &style, None).unwrap();
        fit_verses(&mut item, |probe| {
            Some(slide_texts(probe).iter().map(|t| t.len() < 3).collect())
        });
        let Body::Slides { content, .. } = &item.body else {
            panic!("a passage is slides");
        };
        let last = content.sections[0].slides.last().unwrap();
        assert_eq!(last.last().unwrap().plain_text(), "a Some say");
    }

    #[test]
    fn running_on_by_words_keeps_words_whole_and_headings_with_them() {
        let passages = opal_bible::parse("John 3:2").unwrap();
        let style = VerseStyle {
            layout: opal_api::VerseLayout::Continuous,
            ..VerseStyle::numbered(false)
        };
        let item = all_fit(passage_item(&annotated(), "smp", &passages, &style, None).unwrap());
        let Body::Slides { content, .. } = &item.body else {
            panic!("a passage is slides");
        };
        let texts: Vec<String> = content.sections[0].slides[0]
            .iter()
            .map(Line::plain_text)
            .collect();
        assert_eq!(
            texts,
            [
                "The Answer",
                "He said, \u{2018}Love the Lord.a\u{2019} Then he went.",
                "a Or above",
            ]
        );
    }

    #[test]
    fn carried_words_keep_jesus_words_headings_and_notes() {
        let bible = annotated();
        let passages = opal_bible::parse("John 3:2-3").unwrap();
        let carried = carry("smp", &bible, &passages);
        let back = carried_bible(&carried);
        assert_eq!(
            back.books[0].chapters[0].verses[0],
            bible.books[0].chapters[0].verses[1]
        );
        assert_eq!(
            back.books[0].chapters[0].verses[1],
            bible.books[0].chapters[0].verses[2]
        );
    }

    fn all_fit(mut item: Item) -> Item {
        fit_verses(&mut item, |probe| {
            Some(vec![true; slide_texts(probe).len()])
        });
        item
    }

    #[test]
    fn each_verse_has_a_slide_of_its_own() {
        let passages = opal_bible::parse("John 3:1-3").unwrap();
        let item = passage_item(
            &bible(),
            "smp",
            &passages,
            &VerseStyle::numbered(true),
            None,
        )
        .unwrap();
        assert!(!needs_fitting(&item));
        assert_eq!(slide_texts(&item).len(), 3);
    }

    #[test]
    fn running_on_carries_a_verse_onto_the_next_slide() {
        let passages = opal_bible::parse("John 3:1-3").unwrap();
        let style = VerseStyle {
            layout: opal_api::VerseLayout::Continuous,
            ..VerseStyle::numbered(true)
        };
        let mut item = passage_item(&bible(), "smp", &passages, &style, None).unwrap();
        // A slide holds 25 characters here.
        fit_verses(&mut item, |probe| {
            Some(
                slide_texts(probe)
                    .iter()
                    .map(|lines| lines[0].len() <= 25)
                    .collect(),
            )
        });
        assert_eq!(
            slide_texts(&item),
            [
                vec!["1 Words of 3:1. 2 Words".to_owned()],
                vec!["of 3:2. 3 Words of 3:3.".to_owned()],
            ]
        );
        // A slide that starts part-way through a verse goes by that verse.
        assert_eq!(slide_starts(&item, "p1"), ["3:1", "3:2"]);
    }

    #[test]
    fn only_new_chapters_get_their_number() {
        let passages = opal_bible::parse("John 3:4-4:2").unwrap();
        let style = VerseStyle {
            new_chapters_only: true,
            ..lines()
        };
        let item = all_fit(passage_item(&bible(), "smp", &passages, &style, None).unwrap());
        assert_eq!(
            slide_texts(&item)[0],
            [
                "3:4 Words of 3:4.",
                "5 Words of 3:5.",
                "4:1 Words of 4:1.",
                "2 Words of 4:2."
            ]
        );
        // Otherwise every verse names its chapter.
        let every = all_fit(passage_item(&bible(), "smp", &passages, &lines(), None).unwrap());
        assert_eq!(slide_texts(&every)[0][1], "3:5 Words of 3:5.");
        // A passage in one chapter shows verse numbers alone.
        let one = all_fit(
            passage_item(
                &bible(),
                "smp",
                &opal_bible::parse("John 3:4-5").unwrap(),
                &style,
                None,
            )
            .unwrap(),
        );
        assert_eq!(slide_texts(&one)[0][0], "4 Words of 3:4.");
    }

    #[test]
    fn references_use_the_chosen_separators_and_names() {
        let style = VerseStyle {
            separators: Separators::from_text(",", "-", ".", ""),
            book_names: opal_api::BookNames::English,
            ..lines()
        };
        let read = bible();
        let passages = style.parse("Jean 3,1-2.5", &read).unwrap();
        let item = all_fit(passage_item(&read, "smp", &passages, &style, None).unwrap());
        assert_eq!(item.title, "John 3,1-2.5 (SMP)");
        let Body::Slides { content, .. } = &item.body else {
            panic!("a slides item")
        };
        assert_eq!(content.sections[0].label.as_deref(), Some("John 3,1-2"));
        // Across chapters, the verse number takes the verse separator.
        let across = all_fit(
            passage_item(
                &read,
                "smp",
                &style.parse("John 3,5-4,1", &read).unwrap(),
                &style,
                None,
            )
            .unwrap(),
        );
        assert_eq!(slide_texts(&across)[0][1], "4,1 Words of 4:1.");
        // The Bible's own names by default, and to the end of a chapter.
        let own = VerseStyle::numbered(true);
        let open = ended(own.parse("John 3:4-end", &read).unwrap(), &read);
        assert_eq!(own.reference(&open, &read), "Jean 3:4–5");
        assert_eq!(
            book_name(&read, "John", opal_api::BookNames::Application),
            "John"
        );
    }

    #[test]
    fn whole_verses_go_on_a_slide_as_they_fit() {
        let passages = opal_bible::parse("John 3:1-5").unwrap();
        let style = lines();
        let mut item = passage_item(&bible(), "smp", &passages, &style, None).unwrap();
        assert!(needs_fitting(&item));
        assert_eq!(slide_texts(&item).len(), 5, "a verse a slide until fitted");
        // A slide holds three lines here: more don't fit.
        let mut asked = 0;
        fit_verses(&mut item, |probe| {
            asked += 1;
            Some(
                slide_texts(probe)
                    .iter()
                    .map(|lines| lines.len() <= 3)
                    .collect(),
            )
        });
        assert!(!needs_fitting(&item));
        // Each slide goes by where it starts.
        assert_eq!(slide_starts(&item, "p1"), ["3:1", "3:4"]);
        assert_eq!(
            slide_texts(&item),
            [
                vec!["1 Words of 3:1.", "2 Words of 3:2.", "3 Words of 3:3."],
                vec!["4 Words of 3:4.", "5 Words of 3:5."],
            ]
        );
        assert_eq!(asked, 2, "one measure for each slide made");
    }

    #[test]
    fn a_verse_too_long_for_a_slide_has_one_to_itself() {
        let passages = opal_bible::parse("John 3:1-3").unwrap();
        let style = VerseStyle {
            layout: opal_api::VerseLayout::ContinuousWholeVerses,
            ..VerseStyle::numbered(true)
        };
        let mut item = passage_item(&bible(), "smp", &passages, &style, None).unwrap();
        // Nothing fits: each verse still gets a slide, whole.
        fit_verses(&mut item, |probe| {
            Some(vec![false; slide_texts(probe).len()])
        });
        assert_eq!(slide_texts(&item).len(), 3);
        // Running on, two verses share one line.
        let mut item = passage_item(&bible(), "smp", &passages, &style, None).unwrap();
        fit_verses(&mut item, |probe| {
            Some(
                slide_texts(probe)
                    .iter()
                    .map(|lines| lines[0].len() < 40)
                    .collect(),
            )
        });
        assert_eq!(
            slide_texts(&item),
            [
                vec!["1 Words of 3:1. 2 Words of 3:2."],
                vec!["3 Words of 3:3."]
            ]
        );
    }

    /// The sample Bible with paragraph and poetry marks in John 3: verse 2
    /// starts a paragraph, and verse 3 is two lines of poetry, the second
    /// indented.
    fn marked() -> Bible {
        use opal_bible::{BreakKind, VerseBreak};
        let mut bible = bible();
        let verses = &mut bible.books[0].chapters[0].verses;
        verses[1].breaks = vec![VerseBreak {
            at: 0,
            kind: BreakKind::Paragraph,
        }];
        verses[2].text = "Words of 3:3. And more.".into();
        verses[2].breaks = vec![
            VerseBreak {
                at: 0,
                kind: BreakKind::Poetry(1),
            },
            VerseBreak {
                at: "Words of 3:3. ".len(),
                kind: BreakKind::Poetry(2),
            },
        ];
        bible
    }

    #[test]
    fn marked_paragraphs_and_poetry_start_new_lines() {
        let passages = opal_bible::parse("John 3:1-4").unwrap();
        // A verse a slide: a mark inside a verse breaks its line, and the
        // second level of poetry is indented.
        let item = passage_item(
            &marked(),
            "smp",
            &passages,
            &VerseStyle::numbered(true),
            None,
        )
        .unwrap();
        assert_eq!(
            slide_texts(&item)[2],
            ["3 Words of 3:3.", "\u{2003}\u{2003}And more."]
        );
        // Running on: a verse that starts a paragraph starts a new line.
        let style = VerseStyle {
            layout: opal_api::VerseLayout::ContinuousWholeVerses,
            ..VerseStyle::numbered(true)
        };
        let mut item = passage_item(&marked(), "smp", &passages, &style, None).unwrap();
        fit_verses(&mut item, |probe| {
            Some(vec![true; slide_texts(probe).len()])
        });
        assert_eq!(
            slide_texts(&item),
            [vec![
                "1 Words of 3:1.",
                "2 Words of 3:2.",
                "3 Words of 3:3.",
                "\u{2003}\u{2003}And more. 4 Words of 3:4.",
            ]]
        );
        // What was kept for fitting goes once the verses are fitted.
        let marker = &item.metadata[&MetadataKey::new(PASSAGE_KEY)];
        assert!(marker.get(LINE_STARTS_KEY).is_none());
        // Running on word by word, the same lines break.
        let style = VerseStyle {
            layout: opal_api::VerseLayout::Continuous,
            ..VerseStyle::numbered(true)
        };
        let mut item = passage_item(&marked(), "smp", &passages, &style, None).unwrap();
        fit_verses(&mut item, |probe| {
            Some(vec![true; slide_texts(probe).len()])
        });
        assert_eq!(
            slide_texts(&item),
            [vec![
                "1 Words of 3:1.",
                "2 Words of 3:2.",
                "3 Words of 3:3.",
                "\u{2003}\u{2003}And more. 4 Words of 3:4.",
            ]]
        );
        // A verse a line: each verse's own lines.
        let item = all_fit(passage_item(&marked(), "smp", &passages, &lines(), None).unwrap());
        assert_eq!(slide_texts(&item)[0].len(), 5);
    }

    #[test]
    fn bibles_without_marks_run_on_as_before() {
        let passages = opal_bible::parse("John 3:1-3").unwrap();
        let style = VerseStyle {
            layout: opal_api::VerseLayout::ContinuousWholeVerses,
            ..VerseStyle::numbered(true)
        };
        let item = passage_item(&bible(), "smp", &passages, &style, None).unwrap();
        let marker = &item.metadata[&MetadataKey::new(PASSAGE_KEY)];
        assert!(marker.get(LINE_STARTS_KEY).is_none());
        assert_eq!(
            slide_texts(&all_fit(item)),
            [vec!["1 Words of 3:1. 2 Words of 3:2. 3 Words of 3:3."]]
        );
    }

    #[test]
    fn carried_words_keep_their_marks() {
        let bible = marked();
        let passages = opal_bible::parse("John 3:2-3").unwrap();
        let carried = carry("smp", &bible, &passages);
        let json = serde_json::to_value(&carried).unwrap();
        assert_eq!(
            json["books"][0]["chapters"][0]["verses"][1]["breaks"],
            serde_json::json!([[0, "q1"], [14, "q2"]])
        );
        let back = carried_bible(&carried);
        assert_eq!(
            back.books[0].chapters[0].verses,
            bible.books[0].chapters[0].verses[1..3]
        );
        // Marks that change are a change to the words.
        let plain = carry("smp", &self::bible(), &passages);
        assert!(!same_words(std::slice::from_ref(&carried), &[plain]));
        let same = std::slice::from_ref(&carried);
        assert!(same_words(same, same));
    }

    #[test]
    fn unmeasured_verses_go_two_to_a_slide() {
        let mut first = bible();
        first.info.language = Some("en".into());
        let french = second(Some("fr"), "LSG");
        let passages = opal_bible::parse("John 3:1-5").unwrap();
        let mut item =
            passage_item(&first, "smp", &passages, &lines(), Some((&french, "lsg"))).unwrap();
        fit_verses(&mut item, |_| None);
        assert_eq!(slide_texts(&item).len(), 3);
        // The second Bible's words are grouped the same way.
        let Body::Slides { content, .. } = &item.body else {
            panic!("a slides item")
        };
        let under = &content.translations[&LanguageTag::from("fr")][&SectionId::from("p1")];
        assert_eq!(under.slides.len(), 3);
        let lines: Vec<String> = under.slides[0].iter().map(Line::plain_text).collect();
        assert_eq!(lines, ["1 Paroles 1"], "the second has no verse 2");
    }
}
