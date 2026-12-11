//! Songs copied from a web page, an email or a document, for Import song
//! (`library.prepare_song`): the whole page as copied, menus, album lists
//! and all. Opal's rules find the title, authors, CCLI number, key,
//! copyright, publisher, topics and words, and leave out the rest.
//!
//! Lines such as `Authors`, `Song Number` or `Default Key` label the line
//! after them (or the rest of their own line, after a colon). A `Lyrics`
//! line starts the words; the next label (`Themes`, `Copyrights`…) or a
//! `©` line ends them. Without one, the words start at the first section
//! heading. Labels Opal guesses for sections without one are recorded as
//! changes, so they can be shown and undone.

use opal_api::{DraftChange, DraftChangeKind, DraftLine, DraftSection, SongDraft, SourceLine};
use opal_model::{Author, Line, SectionType};

use crate::draft::{Draft, DraftKind, DraftSection as BuildSection, section_word};
use crate::{Format, ImportOutput, Importer, TextFormat, meta};

/// What a label line names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Authors,
    Ccli,
    Key,
    Copyright,
    Publisher,
    Topics,
    /// The words start after it.
    Lyrics,
    /// A label for something Opal doesn't keep (`Catalogs`); it ends the
    /// words like any other.
    Other,
}

/// Labels, lower case, without a trailing colon or "click to copy".
const LABELS: &[(&str, Field)] = &[
    ("title", Field::Title),
    ("song title", Field::Title),
    ("authors", Field::Authors),
    ("author", Field::Authors),
    ("writers", Field::Authors),
    ("writer", Field::Authors),
    ("songwriters", Field::Authors),
    ("words and music by", Field::Authors),
    ("words & music by", Field::Authors),
    ("written by", Field::Authors),
    ("words by", Field::Authors),
    ("song number", Field::Ccli),
    ("ccli song number", Field::Ccli),
    ("ccli song #", Field::Ccli),
    ("ccli song no", Field::Ccli),
    ("ccli song no.", Field::Ccli),
    ("ccli number", Field::Ccli),
    ("ccli #", Field::Ccli),
    ("ccli", Field::Ccli),
    ("default key", Field::Key),
    ("original key", Field::Key),
    ("key", Field::Key),
    ("copyrights", Field::Copyright),
    ("copyright", Field::Copyright),
    ("administrators", Field::Publisher),
    ("administrator", Field::Publisher),
    ("admin", Field::Publisher),
    ("publishers", Field::Publisher),
    ("publisher", Field::Publisher),
    ("themes", Field::Topics),
    ("theme", Field::Topics),
    ("topics", Field::Topics),
    ("lyrics", Field::Lyrics),
    ("words", Field::Lyrics),
    ("catalogs", Field::Other),
    ("catalog", Field::Other),
    ("chords", Field::Other),
    ("ccli license #", Field::Other),
    ("ccli licence #", Field::Other),
];

/// The field a line labels, and the value on the same line if there is one
/// (`Key: G`, `CCLI Song # 6016351`).
fn label(line: &str) -> Option<(Field, Option<String>)> {
    let trimmed = line.trim();
    let lower = trimmed.to_lowercase();
    let bare = lower
        .trim_end_matches("click to copy")
        .trim()
        .trim_end_matches(':')
        .trim();
    if let Some((_, field)) = LABELS.iter().find(|(name, _)| *name == bare) {
        return Some((*field, None));
    }
    // "Label: value" on one line.
    if let Some((name, value)) = trimmed.split_once(':') {
        let name = name.trim().to_lowercase();
        if let Some((_, field)) = LABELS.iter().find(|(label, _)| *label == name)
            && !value.trim().is_empty()
            && *field != Field::Lyrics
        {
            return Some((*field, Some(value.trim().to_owned())));
        }
    }
    // "CCLI Song # 6016351".
    for prefix in [
        "ccli song #",
        "ccli song no.",
        "ccli song no",
        "ccli song",
        "ccli #",
    ] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let digits: String = rest.chars().filter(char::is_ascii_digit).collect();
            if !digits.is_empty() && rest.trim().chars().all(|c| c.is_ascii_digit() || c == ' ') {
                return Some((Field::Ccli, Some(digits)));
            }
        }
    }
    None
}

/// Whether `line` is a copyright line.
fn is_copyright(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('©')
        || line.to_lowercase().starts_with("copyright ")
        || line.to_lowercase().starts_with("(c) ")
        || line.eq_ignore_ascii_case("public domain")
}

/// Each section's type and number, from its label: the label's own
/// number, or else its place among the sections of its type (the second
/// chorus is 2).
fn numbered(labels: &[&str]) -> Vec<(SectionType, String)> {
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    labels
        .iter()
        .map(|label| {
            let (kind, number) = heading(label).unwrap_or((SectionType::Other, None));
            let count = counts.entry(kind.as_str().to_owned()).or_default();
            *count += 1;
            (kind, number.unwrap_or_else(|| count.to_string()))
        })
        .collect()
}

/// The tag a verse order uses for each section, as the song editor writes
/// it: its type's letter and number (`V1`, `C1`, `B1`).
#[must_use]
pub fn order_tags(labels: &[&str]) -> Vec<String> {
    numbered(labels)
        .into_iter()
        .map(|(kind, number)| format!("{}{number}", kind.jump_letter()))
        .collect()
}

/// Whether `line` names a section: a section word, optionally numbered,
/// optionally followed by `:` (`Verse 1`, `Chorus`, `Pre-Chorus 2`).
#[must_use]
pub fn heading(line: &str) -> Option<(SectionType, Option<String>)> {
    let line = line
        .trim()
        .trim_end_matches(':')
        .trim_start_matches(['[', '('])
        .trim_end_matches([']', ')'])
        .trim();
    if line.is_empty() || line.chars().count() > 24 {
        return None;
    }
    let (word, number) = match line.rsplit_once(' ') {
        Some((word, number)) if number.chars().all(|c| c.is_ascii_digit()) => {
            (word, Some(number.to_owned()))
        }
        _ => (line, None),
    };
    if word.chars().count() < 3 {
        return None;
    }
    section_word(word).map(|section| (section, number))
}

/// Splits a list of names or topics: at commas, bars, semicolons, "and"
/// and "&", and where words ran together when copied (`Jonas MyrinMatt
/// Redman`, `AdorationBlessing`).
pub(crate) fn split_names(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    for part in text.split([',', '|', ';', '/']) {
        for part in part.split(" & ") {
            for part in part.split(" and ") {
                parts.extend(split_run_together(part.trim()));
            }
        }
    }
    parts.retain(|part| !part.is_empty());
    parts
}

/// Splits `text` where a lower-case letter runs straight into a capital
/// that starts a new name, keeping prefixes such as Mc, Mac and De.
fn split_run_together(text: &str) -> Vec<String> {
    const PREFIXES: &[&str] = &["Mc", "Mac", "De", "Di", "Da", "La", "Le", "Van", "Von", "O"];
    let chars: Vec<char> = text.chars().collect();
    let mut parts = Vec::new();
    let mut start = 0;
    for i in 1..chars.len() {
        if !(chars[i - 1].is_lowercase() && chars[i].is_uppercase()) {
            continue;
        }
        // The word so far, from its last space.
        let word_start = chars[start..i]
            .iter()
            .rposition(|c| c.is_whitespace())
            .map_or(start, |p| start + p + 1);
        let word: String = chars[word_start..i].iter().collect();
        if PREFIXES.contains(&word.as_str()) {
            continue;
        }
        parts.push(chars[start..i].iter().collect::<String>().trim().to_owned());
        start = i;
    }
    parts.push(chars[start..].iter().collect::<String>().trim().to_owned());
    parts
}

/// A key as Opal writes it (`G`, `Bb`, `F#m`), if `text` is one.
#[must_use]
pub fn key(text: &str) -> Option<String> {
    let text = text.trim();
    let mut chars = text.chars();
    let note = chars.next().filter(|c| ('A'..='G').contains(c))?;
    let rest: String = chars.collect();
    let (accidental, rest) = match rest.chars().next() {
        Some('#' | '♯') => ("#", &rest[rest.chars().next()?.len_utf8()..]),
        Some('b' | '♭') => ("b", &rest[rest.chars().next()?.len_utf8()..]),
        _ => ("", rest.as_str()),
    };
    let minor = match rest.trim().to_lowercase().as_str() {
        "" | "maj" | "major" => "",
        "m" | "min" | "minor" => "m",
        _ => return None,
    };
    Some(format!("{note}{accidental}{minor}"))
}

/// Where a line of a draft's words came from: its section, slide and line
/// in the draft, and its line in the source (0 is the first).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trace {
    /// The section, slide and line in [`SongDraft::sections`].
    pub at: (usize, usize, usize),
    /// The line in [`SongDraft::source`].
    pub source: usize,
}

/// Reads a song from copied text. The draft has no words when Opal found
/// none.
#[must_use]
pub fn read(text: &str) -> SongDraft {
    read_traced(text, None).0
}

/// Whether Opal's rules were sure where the words are: a `Lyrics` label
/// or section headings marked them.
#[must_use]
pub fn sure_of_words(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    lines.iter().any(|line| heading(line).is_some())
        || lines
            .iter()
            .any(|line| matches!(label(line), Some((Field::Lyrics, None))))
}

/// A block of words, with its heading if it has one: line numbers, by
/// slide.
struct Block {
    heading: Option<String>,
    slides: Vec<Vec<usize>>,
}

/// Reads a song from copied text, and where each line of its words came
/// from. `words` overrides where the words are: the first and last lines
/// (0 is the first), when something else found them.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "one pass over the lines: details, then the words"
)]
pub fn read_traced(text: &str, words: Option<(usize, usize)>) -> (SongDraft, Vec<Trace>) {
    let lines: Vec<String> = text
        .replace('\u{a0}', " ")
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|line| line.trim_end().to_owned())
        .collect();
    let mut used = vec![false; lines.len()];
    let mut song = SongDraft::default();
    let mut title_line = None;

    // The labelled details, and where the labels are.
    let mut labelled = vec![None; lines.len()];
    let mut lyrics_marker = None;
    let mut i = 0;
    while i < lines.len() {
        let Some((field, inline)) = label(&lines[i]) else {
            if is_copyright(&lines[i]) && song.copyright.is_none() {
                song.copyright = Some(lines[i].trim().to_owned());
                used[i] = true;
                labelled[i] = Some(Field::Copyright);
            }
            i += 1;
            continue;
        };
        labelled[i] = Some(field);
        if field == Field::Lyrics {
            // A menu's "Lyrics" is followed by another label ("Chords").
            let next = (i + 1..lines.len()).find(|&n| !lines[n].trim().is_empty());
            if next.is_some_and(|n| label(&lines[n]).is_none()) {
                lyrics_marker = Some(i);
            }
            i += 1;
            continue;
        }
        let (value, at) = if let Some(value) = inline {
            (value, i)
        } else {
            let Some(next) = (i + 1..lines.len()).find(|&n| !lines[n].trim().is_empty()) else {
                break;
            };
            if label(&lines[next]).is_some() {
                i += 1;
                continue;
            }
            (lines[next].trim().to_owned(), next)
        };
        let mut take = |at: usize| {
            used[i] = true;
            used[at] = true;
            labelled[at] = Some(field);
        };
        match field {
            Field::Title if title_line.is_none() => {
                title_line = Some(at);
                song.title = DraftLine::plain(value);
                take(at);
            }
            Field::Authors if song.authors.is_empty() => {
                song.authors = split_names(&value);
                take(at);
            }
            Field::Ccli if song.ccli.is_none() => {
                let digits: String = value.chars().filter(char::is_ascii_digit).collect();
                if !digits.is_empty() {
                    song.ccli = Some(digits);
                    take(at);
                }
            }
            Field::Key if song.key.is_none() => {
                if let Some(key) = key(&value) {
                    song.key = Some(key);
                    take(at);
                }
            }
            Field::Copyright => {
                if song.copyright.is_none() {
                    song.copyright = Some(value);
                }
                take(at);
            }
            Field::Publisher if song.publisher.is_none() => {
                song.publisher = Some(value);
                take(at);
            }
            Field::Topics if song.topics.is_empty() => {
                song.topics = split_names(&value);
                take(at);
            }
            _ => {}
        }
        i = at + 1;
    }

    // Where the words are.
    let ends_words = |n: usize| labelled[n].is_some() || is_copyright(&lines[n]);
    let first_heading = |from: usize| {
        (from..lines.len()).find(|&n| labelled[n].is_none() && heading(&lines[n]).is_some())
    };
    let start = match lyrics_marker {
        Some(marker) => marker + 1,
        None => first_heading(0).unwrap_or_else(|| {
            // No headings: the words follow the title, or start the text.
            // A short first line on its own, before an empty line, is the
            // title.
            let first = (0..lines.len()).find(|&n| !lines[n].trim().is_empty() && !ends_words(n));
            let alone = first.filter(|&n| {
                title_line.is_none()
                    && lines[n].trim().chars().count() <= 60
                    && lines.get(n + 1).is_none_or(|next| next.trim().is_empty())
            });
            let after = title_line.or(alone).map_or(0, |t| t + 1);
            (after..lines.len())
                .find(|&n| !lines[n].trim().is_empty() && !ends_words(n))
                .unwrap_or(lines.len())
        }),
    };
    let end = (start..lines.len())
        .find(|&n| ends_words(n))
        .unwrap_or(lines.len());
    let (start, end) = match words {
        Some((first, last)) if first <= last && last < lines.len() => (first, last + 1),
        _ => (start, end),
    };
    if let Some(marker) = lyrics_marker {
        used[marker] = true;
    }

    // No title label: the first line, if it comes before the words and
    // isn't a detail.
    if title_line.is_none()
        && let Some(first) = (0..start.min(lines.len()))
            .find(|&n| !lines[n].trim().is_empty() && labelled[n].is_none())
        && lines[first].trim().chars().count() <= 100
    {
        song.title = DraftLine::plain(lines[first].trim());
        used[first] = true;
    }

    // Blocks of words, each with its heading if it has one.
    let mut blocks: Vec<Block> = Vec::new();
    let mut slide: Vec<usize> = Vec::new();
    let flush = |blocks: &mut Vec<Block>, slide: &mut Vec<usize>, new_block: bool| {
        if slide.is_empty() {
            return;
        }
        if new_block || blocks.is_empty() {
            blocks.push(Block {
                heading: None,
                slides: Vec::new(),
            });
        }
        if let Some(block) = blocks.last_mut() {
            block.slides.push(std::mem::take(slide));
        }
    };
    let any_heading = (start..end).any(|n| heading(&lines[n]).is_some());
    for n in start..end {
        let line = lines[n].trim();
        if line.is_empty() {
            // Without headings, each block of lines is a section of its own.
            flush(&mut blocks, &mut slide, !any_heading);
            continue;
        }
        if heading(line).is_some() {
            flush(&mut blocks, &mut slide, false);
            blocks.push(Block {
                heading: Some(line.trim_end_matches(':').to_owned()),
                slides: Vec::new(),
            });
            used[n] = true;
            continue;
        }
        slide.push(n);
        used[n] = true;
    }
    flush(&mut blocks, &mut slide, !any_heading);
    blocks.retain(|block| !block.slides.is_empty());

    // Identical blocks are one section sung again: the verse order says so.
    // Blocks with different headings stay apart, even with the same words
    // (a tag and an ending often share a line).
    let text_of = |block: &Block| -> Vec<String> {
        std::iter::once(block.heading.clone().unwrap_or_default().to_lowercase())
            .chain(
                block
                    .slides
                    .iter()
                    .flatten()
                    .map(|&n| lines[n].trim().to_lowercase()),
            )
            .collect()
    };
    let mut kept: Vec<(usize, Vec<String>)> = Vec::new();
    let mut order: Vec<usize> = Vec::new();
    let mut repeats = vec![0_usize; blocks.len()];
    for (b, block) in blocks.iter().enumerate() {
        let words = text_of(block);
        if let Some(k) = kept.iter().position(|(_, kept)| *kept == words) {
            repeats[kept[k].0] += 1;
            order.push(k);
        } else {
            order.push(kept.len());
            kept.push((b, words));
        }
    }

    // Labels: the source's, or guessed (a repeated block is the chorus).
    let mut verses = 0;
    let mut next_change = 0_u32;
    let mut traces = Vec::new();
    for (b, _) in &kept {
        let block = &blocks[*b];
        let (label, guessed) = match &block.heading {
            Some(heading) => (heading.clone(), false),
            None if repeats[*b] > 0 => ("Chorus".to_owned(), true),
            None => {
                verses += 1;
                (format!("Verse {verses}"), true)
            }
        };
        let label_change = guessed.then(|| {
            let id = next_change;
            next_change += 1;
            song.changes.push(DraftChange {
                id,
                kind: DraftChangeKind::Label,
                model: false,
            });
            id
        });
        for (slide_index, slide) in block.slides.iter().enumerate() {
            for (line_index, &n) in slide.iter().enumerate() {
                traces.push(Trace {
                    at: (song.sections.len(), slide_index, line_index),
                    source: n,
                });
            }
        }
        song.sections.push(DraftSection {
            label,
            label_change,
            slides: block
                .slides
                .iter()
                .map(|slide| {
                    slide
                        .iter()
                        .map(|&n| DraftLine::plain(lines[n].trim()))
                        .collect()
                })
                .collect(),
        });
    }
    if kept.len() < blocks.len() {
        let labels: Vec<&str> = song.sections.iter().map(|s| s.label.as_str()).collect();
        let tags = order_tags(&labels);
        song.verse_order = Some(
            order
                .iter()
                .map(|&k| tags[k].clone())
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    // No title anywhere: the first line of the words.
    if song.title.text().trim().is_empty()
        && let Some(first) = song
            .sections
            .first()
            .and_then(|s| s.slides.first())
            .and_then(|s| s.first())
    {
        song.title = DraftLine::plain(
            first
                .text()
                .trim_end_matches([',', ';', '.', ':', '!'])
                .to_owned(),
        );
    }
    song.source = lines
        .into_iter()
        .zip(used)
        .map(|(text, used)| SourceLine { text, used })
        .collect();
    (song, traces)
}

/// Applies the copyright separator: ` | ` between holders instead of `;`.
#[must_use]
pub fn bar_separated(copyright: &str) -> String {
    copyright
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" | ")
}

/// Makes a song from a draft a person has checked (`library.add_song`).
/// The output has no items when the draft has no words.
#[must_use]
pub fn song(importer: &mut Importer, song: &SongDraft) -> ImportOutput {
    let mut out = ImportOutput::default();
    let mut draft = Draft::new(DraftKind::Song);
    let mut names = std::collections::BTreeMap::<String, String>::new();
    let labels: Vec<&str> = song.sections.iter().map(|s| s.label.as_str()).collect();
    let numbers = numbered(&labels);
    let tags = order_tags(&labels);
    for (n, section) in song.sections.iter().enumerate() {
        let slides: Vec<Vec<Line>> = section
            .slides
            .iter()
            .map(|slide| {
                slide
                    .iter()
                    .map(DraftLine::text)
                    .map(|text| text.trim().to_owned())
                    .filter(|text| !text.is_empty())
                    .map(Line::Text)
                    .collect::<Vec<_>>()
            })
            .filter(|slide| !slide.is_empty())
            .collect();
        if slides.is_empty() {
            continue;
        }
        let (section_type, number) = numbers[n].clone();
        let name = format!("s{n}");
        names.insert(tags[n].to_uppercase(), name.clone());
        draft.sections.push(BuildSection {
            name,
            section_type,
            number: Some(number),
            label: Some(section.label.trim().to_owned()),
            slides,
        });
    }
    if draft.sections.is_empty() {
        return out;
    }
    draft.add_title(&song.title.text());
    for author in &song.authors {
        draft.add_author(author, None);
    }
    draft
        .authors
        .retain(|author: &Author| !author.name.is_empty());
    draft.ccli.clone_from(&song.ccli);
    draft.key.clone_from(&song.key);
    draft.copyright = song
        .copyright
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned);
    for topic in &song.topics {
        draft.add_topic(topic);
    }
    if let Some(publisher) = song
        .publisher
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        draft.metadata.insert(
            meta::PUBLISHER,
            serde_json::Value::String(publisher.to_owned()),
        );
    }
    if let Some(order) = &song.verse_order {
        let names: Option<Vec<String>> = order
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|tag| !tag.is_empty())
            .map(|tag| names.get(&tag.to_uppercase()).cloned())
            .collect();
        draft.order = names.filter(|names| !names.is_empty());
    }
    draft.finish(
        importer,
        Format::File(TextFormat::Plain),
        "copied text",
        None,
        &mut out,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ids;

    const PAGE: &str = include_str!("../tests/samples/copied/songselect-page.txt");

    fn words(song: &SongDraft) -> Vec<(String, Vec<String>)> {
        song.sections
            .iter()
            .map(|section| {
                (
                    section.label.clone(),
                    section
                        .slides
                        .iter()
                        .flatten()
                        .map(DraftLine::text)
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn a_songselect_page_as_copied() {
        let song = read(PAGE);
        // The copy lost the title's first letter; rules keep it as it is.
        assert_eq!(song.title.text(), "mazing Grace");
        assert_eq!(song.authors, ["John Newton", "John Rees"]);
        assert_eq!(song.ccli.as_deref(), Some("22025"));
        assert_eq!(song.key.as_deref(), Some("G"));
        assert_eq!(song.copyright.as_deref(), Some("Public Domain"));
        assert_eq!(song.publisher.as_deref(), Some("Public Domain"));
        assert_eq!(song.topics, ["Grace", "Salvation", "Christian Life"]);
        let labels: Vec<_> = words(&song).into_iter().map(|(label, _)| label).collect();
        assert_eq!(labels, ["Verse 1", "Verse 2", "Verse 3"]);
        assert!(song.changes.is_empty(), "every label is the page's own");
        assert_eq!(song.verse_order, None);
        assert_eq!(
            words(&song)[0].1[0],
            "Amazing grace how sweet the sound",
            "rules never add punctuation"
        );
        // The album list is not used.
        let album = song
            .source
            .iter()
            .find(|line| line.text == "Hymns of Faith")
            .unwrap();
        assert!(!album.used);
    }

    #[test]
    fn plain_words_get_guessed_labels_and_an_order() {
        let text = "Amazing Love\n\nFirst verse line\nSecond verse line\n\nChorus line one\nChorus line two\n\nThird verse line\n\nChorus line one\nChorus line two\n";
        let song = read(text);
        assert_eq!(song.title.text(), "Amazing Love");
        let labels: Vec<_> = words(&song).into_iter().map(|(label, _)| label).collect();
        assert_eq!(labels, ["Verse 1", "Chorus", "Verse 2"]);
        assert_eq!(song.changes.len(), 3);
        assert!(
            song.changes
                .iter()
                .all(|c| c.kind == DraftChangeKind::Label)
        );
        assert_eq!(song.verse_order.as_deref(), Some("V1 C1 V2 C1"));
    }

    #[test]
    fn names_that_ran_together() {
        assert_eq!(
            split_names("Jonas MyrinMatt Redman"),
            ["Jonas Myrin", "Matt Redman"]
        );
        assert_eq!(split_names("Stephen McWhirter"), ["Stephen McWhirter"]);
        assert_eq!(
            split_names("Keith Getty, Kristyn Getty & Ed Cash"),
            ["Keith Getty", "Kristyn Getty", "Ed Cash"]
        );
    }

    #[test]
    fn keys_and_separators() {
        assert_eq!(key("G").as_deref(), Some("G"));
        assert_eq!(key("Bb minor").as_deref(), Some("Bbm"));
        assert_eq!(key("Hello"), None);
        assert_eq!(
            bar_separated("© 2011 Atlas Mountain Songs; sixsteps Music"),
            "© 2011 Atlas Mountain Songs | sixsteps Music"
        );
    }

    #[test]
    fn a_checked_draft_becomes_a_song() {
        let mut draft = read(PAGE);
        draft.title = DraftLine::plain("Amazing Grace");
        let out = song(&mut Importer::new(Ids::sequential()), &draft);
        assert_eq!(out.items.len(), 1);
        let item = &out.items[0].item;
        assert_eq!(item.title, "Amazing Grace");
        let lyrics = item.body.lyrics().unwrap();
        assert_eq!(lyrics.sections.len(), 3);
        assert_eq!(lyrics.sections[0].section_type, SectionType::Verse);
        assert!(
            opal_model::validate::validate_item(item)
                .iter()
                .all(|i| !i.is_error())
        );
    }
}
