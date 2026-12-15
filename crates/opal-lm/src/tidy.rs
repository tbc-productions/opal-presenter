//! Asking the model to tidy a song, and checking what it says.
//!
//! Opal asks twice: first for the song's details from the whole page, then
//! for the lyric lines alone, tidied, which a small model does far better
//! than both at once. The model never retypes a detail: it names the line
//! it is on, and Opal copies the line. It may write a title, authors and topics, each kept
//! only when it is in the source. Its changes to the words are kept only
//! when they add or take out punctuation, change capitals, or change a
//! word to another spelling of the same word; every other word stays as
//! the source has it. Each change is recorded, so a person sees it and can
//! undo it. It never labels sections.

use opal_api::{DraftChange, DraftChangeKind, DraftLine, DraftSegment, SongDraft};
use opal_import::copied::{self, Trace};
use serde::Deserialize;
use std::fmt::Write as _;

/// The most of the source the model is shown.
const MAX_LINES: usize = 600;
const MAX_CHARS: usize = 24_000;

/// What Opal asks first: the song's details, from the whole page.
const DETAILS: &str = "\
The text was copied from a web page or document and may include menus, buttons, album lists and other text that is not part of the song. Find the song's details in it.
Answer with JSON only, in the shape given. The lines of the text are numbered.
- title: the song's title, written as it appears in the text. If the copy cut it short, write it as it appears in full elsewhere in the text.
- authors: the people who wrote the song, one name each, written as in the text.
- topics: the song's themes or topics, if the text lists them, one each.
- ccli_line, key_line, copyright_line, publisher_line: the number of the line with the CCLI song number, the key, the copyright, and the publisher or administrator; 0 when there is none.
- words_first_line, words_last_line: the numbers of the first and last lines of the song's words, section labels included; 0 when there are none.";

/// What Opal tells the model about the lyrics, after the instructions a
/// person can change.
const LYRICS: &str = "\
You are given the song's lyric lines as a JSON array. Answer with a JSON array of the same lines, one for one, in the same order, each tidied as above.

Example: [\"amazing grace how sweet the sound\", \"praise the lord praise the lord\"] becomes [\"Amazing grace, how sweet the sound\", \"Praise the Lord, praise the Lord\"]";

/// The system prompt that asks for the song's details.
#[must_use]
pub fn details_prompt() -> &'static str {
    DETAILS
}

/// The system prompt that asks for the lyrics tidied: the person's
/// instructions, then Opal's.
#[must_use]
pub fn lyrics_prompt(instructions: &str) -> String {
    format!("{}\n\n{LYRICS}", instructions.trim())
}

/// The text with its lines numbered from 1, cut short if it is long.
#[must_use]
pub fn user_message(text: &str) -> String {
    let mut message = String::new();
    for (n, line) in text.lines().take(MAX_LINES).enumerate() {
        if message.len() + line.len() > MAX_CHARS {
            break;
        }
        let _ = writeln!(message, "{}: {}", n + 1, line.trim_end());
    }
    message
}

/// The shape of the details answer, as a JSON Schema. It is text, not a
/// `serde_json::Value`, so its properties keep their order: the model
/// answers in this order.
#[must_use]
pub fn details_schema() -> &'static str {
    r#"{"type":"object","properties":{
"title":{"type":"string"},
"authors":{"type":"array","items":{"type":"string"}},
"topics":{"type":"array","items":{"type":"string"}},
"ccli_line":{"type":"integer","minimum":0},
"key_line":{"type":"integer","minimum":0},
"copyright_line":{"type":"integer","minimum":0},
"publisher_line":{"type":"integer","minimum":0},
"words_first_line":{"type":"integer","minimum":0},
"words_last_line":{"type":"integer","minimum":0}
},"required":["title","authors","topics","ccli_line","key_line","copyright_line","publisher_line","words_first_line","words_last_line"]}"#
}

/// The shape of the lyrics answer: one string a line.
#[must_use]
pub fn lyrics_schema() -> &'static str {
    r#"{"type":"array","items":{"type":"string"}}"#
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Answer {
    title: String,
    authors: Vec<String>,
    topics: Vec<String>,
    ccli_line: usize,
    key_line: usize,
    copyright_line: usize,
    publisher_line: usize,
    words_first_line: usize,
    words_last_line: usize,
}

/// The song in `text` as Opal's rules read it, with the words where the
/// details `answer` puts them when the rules were unsure.
fn read(text: &str, answer: &Answer) -> (SongDraft, Vec<Trace>) {
    let count = text.lines().count();
    let words = (!copied::sure_of_words(text)
        && answer.words_first_line > 0
        && answer.words_first_line <= answer.words_last_line
        && answer.words_last_line <= count)
        .then(|| (answer.words_first_line - 1, answer.words_last_line - 1));
    copied::read_traced(text, words)
}

/// The lyric lines to ask the model to tidy, once it has answered
/// `details`: the song's words as Opal read them, a line each.
#[must_use]
pub fn lyric_lines(text: &str, details: &str) -> Vec<String> {
    let answer = serde_json::from_str::<Answer>(details).unwrap_or_default();
    let (song, traces) = read(text, &answer);
    traces
        .iter()
        .map(|trace| {
            let (section, slide, at) = trace.at;
            song.sections[section].slides[slide][at]
                .text()
                .trim()
                .to_owned()
        })
        .collect()
}

/// Letters and digits, lower case: what a line says, whatever its
/// punctuation and capitals.
fn letters(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `text` is in `source`, ignoring spaces, punctuation and
/// capitals.
fn in_source(text: &str, source: &str) -> bool {
    let text = letters(text);
    !text.is_empty() && source.contains(&text)
}

/// A word with the spellings English varies in folded together, so
/// "saviour" and "savior", or "realise" and "realize", match.
fn folded(word: &str) -> String {
    let mut word = word.to_lowercase();
    for (from, to) in [
        ("our", "or"),
        ("ise", "ize"),
        ("ising", "izing"),
        ("ised", "ized"),
        ("yse", "yze"),
        ("ogue", "og"),
        ("tre", "ter"),
        ("ence", "ense"),
        ("ll", "l"),
        ("ough", "u"),
    ] {
        word = word.replace(from, to);
    }
    word
}

/// Whether `new` says what `old` says: the same letters, or the same
/// words with only some spelt another way.
fn same_words(old: &str, new: &str) -> bool {
    if letters(old) == letters(new) {
        return true;
    }
    let words = |text: &str| -> Vec<String> {
        text.split_whitespace()
            .map(|word| {
                word.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
            })
            .filter(|word| !word.is_empty())
            .collect()
    };
    let (old, new) = (words(old), words(new));
    old.len() == new.len()
        && old.iter().zip(&new).all(|(a, b)| {
            a.eq_ignore_ascii_case(b) || (folded(a) == folded(b) && a.len().abs_diff(b.len()) <= 3)
        })
}

/// Words for God, and Jesus' names, which keep a capital in a line the
/// model wrote in title case.
const NAMES: [&str; 9] = [
    "god", "lord", "jesus", "christ", "father", "spirit", "saviour", "savior", "lamb",
];

fn starts_upper(word: &str) -> bool {
    word.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(char::is_uppercase)
}

/// `new` with the capitals `old` had, when the model wrote it in title
/// case (as small models do, whatever they are asked) and `old` wasn't:
/// only its first word and names for God keep a capital the source didn't
/// have.
fn untitled(old: &str, new: &str) -> String {
    let (olds, news): (Vec<&str>, Vec<&str>) = (
        old.split_whitespace().collect(),
        new.split_whitespace().collect(),
    );
    let worded = |words: &[&str]| -> Vec<bool> {
        words
            .iter()
            .filter(|word| word.chars().any(char::is_alphabetic))
            .map(|word| starts_upper(word))
            .collect()
    };
    let titled = |words: &[&str]| {
        let capitals = worded(words);
        capitals.len() >= 3 && capitals.iter().all(|&upper| upper)
    };
    if olds.len() != news.len() || !titled(&news) || titled(&olds) {
        return new.to_owned();
    }
    let mut words = Vec::with_capacity(news.len());
    for (i, (old, new)) in olds.iter().zip(&news).enumerate() {
        let name = letters(new);
        let keep = i == 0 || starts_upper(old) || NAMES.contains(&name.as_str());
        if keep {
            words.push((*new).to_owned());
        } else {
            let mut lowered = String::with_capacity(new.len());
            let mut done = false;
            for c in new.chars() {
                if !done && c.is_alphabetic() {
                    lowered.extend(c.to_lowercase());
                    done = true;
                } else {
                    lowered.push(c);
                }
            }
            words.push(lowered);
        }
    }
    words.join(" ")
}

/// Character edits from `old` to `new`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edit {
    Same(char),
    Out(char),
    In(char),
}

/// Words (letters, digits and apostrophes) and the single characters
/// between them.
fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        let wordy = c.is_alphanumeric() || c == '\'' || c == '’';
        match (wordy, start) {
            (true, None) => start = Some(i),
            (false, Some(from)) => {
                out.push(&text[from..i]);
                start = None;
            }
            _ => {}
        }
        if !wordy {
            out.push(&text[i..i + c.len_utf8()]);
        }
    }
    if let Some(from) = start {
        out.push(&text[from..]);
    }
    out
}

/// Edits from `old` to `new`, word by word: a word spelt another way is
/// taken out and put back whole, while a word that only changes its
/// capitals changes letter by letter.
fn word_edits(old: &str, new: &str) -> Vec<Edit> {
    let (before, after) = (tokens(old), tokens(new));
    let mut out = Vec::new();
    let (mut outs, mut ins): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    // Within a run of changes, words that differ only in capitals pair up.
    let flush = |out: &mut Vec<Edit>, outs: &mut Vec<&str>, ins: &mut Vec<&str>| {
        let lower = |words: &[&str]| words.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>();
        let (gone, came) = (lower(outs), lower(ins));
        let (mut i, mut j) = (0, 0);
        for step in lcs(
            &gone.iter().collect::<Vec<_>>(),
            &came.iter().collect::<Vec<_>>(),
        ) {
            match step {
                Step::Same(_) => {
                    out.extend(edits(outs[i], ins[j]));
                    i += 1;
                    j += 1;
                }
                Step::Out(_) => {
                    out.extend(outs[i].chars().map(Edit::Out));
                    i += 1;
                }
                Step::In(_) => {
                    out.extend(ins[j].chars().map(Edit::In));
                    j += 1;
                }
            }
        }
        outs.clear();
        ins.clear();
    };
    for edit in lcs(&before, &after) {
        match edit {
            Step::Same(t) => {
                flush(&mut out, &mut outs, &mut ins);
                out.extend(t.chars().map(Edit::Same));
            }
            Step::Out(t) => outs.push(t),
            Step::In(t) => ins.push(t),
        }
    }
    flush(&mut out, &mut outs, &mut ins);
    out
}

#[derive(Debug, Clone, Copy)]
enum Step<T> {
    Same(T),
    Out(T),
    In(T),
}

/// The longest common subsequence of `a` and `b`, walked as steps.
fn lcs<T: PartialEq + Copy>(a: &[T], b: &[T]) -> Vec<Step<T>> {
    let mut table = vec![vec![0_u16; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i][j] = if a[i] == b[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            out.push(Step::Same(a[i]));
            i += 1;
            j += 1;
        } else if j < b.len() && (i == a.len() || table[i][j + 1] >= table[i + 1][j]) {
            out.push(Step::In(b[j]));
            j += 1;
        } else {
            out.push(Step::Out(a[i]));
            i += 1;
        }
    }
    out
}

fn edits(old: &str, new: &str) -> Vec<Edit> {
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    lcs(&a, &b)
        .into_iter()
        .map(|step| match step {
            Step::Same(c) => Edit::Same(c),
            Step::Out(c) => Edit::Out(c),
            Step::In(c) => Edit::In(c),
        })
        .collect()
}

/// What a run of edits changed.
fn kind(out: &str, added: &str) -> DraftChangeKind {
    let (a, b) = (letters(out), letters(added));
    if a.is_empty() && b.is_empty() {
        DraftChangeKind::Punctuation
    } else if a == b {
        DraftChangeKind::Capitals
    } else {
        DraftChangeKind::Spelling
    }
}

/// `new` as segments of `old`, each run of changes a change of its own,
/// numbered from `next` (which moves on).
fn line_changes(
    old: &str,
    new: &str,
    next: &mut u32,
    changes: &mut Vec<DraftChange>,
    title: bool,
) -> DraftLine {
    let mut line = DraftLine::default();
    let mut same = String::new();
    let (mut out, mut added) = (String::new(), String::new());
    let flush_change = |line: &mut DraftLine,
                        out: &mut String,
                        added: &mut String,
                        next: &mut u32,
                        changes: &mut Vec<DraftChange>| {
        if out.is_empty() && added.is_empty() {
            return;
        }
        let id = *next;
        *next += 1;
        changes.push(DraftChange {
            id,
            kind: if title {
                DraftChangeKind::Title
            } else {
                kind(out, added)
            },
            model: true,
        });
        for (text, removed) in [(std::mem::take(out), true), (std::mem::take(added), false)] {
            if !text.is_empty() {
                line.segments.push(DraftSegment {
                    text,
                    change: Some(id),
                    removed,
                });
            }
        }
    };
    for edit in word_edits(old, new) {
        match edit {
            Edit::Same(c) => {
                flush_change(&mut line, &mut out, &mut added, next, changes);
                same.push(c);
            }
            Edit::Out(c) | Edit::In(c) => {
                if !same.is_empty() {
                    line.segments.push(DraftSegment {
                        text: std::mem::take(&mut same),
                        change: None,
                        removed: false,
                    });
                }
                if matches!(edit, Edit::Out(_)) {
                    out.push(c);
                } else {
                    added.push(c);
                }
            }
        }
    }
    flush_change(&mut line, &mut out, &mut added, next, changes);
    if !same.is_empty() {
        line.segments.push(DraftSegment {
            text: same,
            change: None,
            removed: false,
        });
    }
    line
}

/// The song in `text`, read by Opal's rules and tidied with the model's
/// `details` and `lyrics` answers where they pass Opal's checks. `model`
/// names the model. A details answer that can't be read leaves the rules'
/// song, saying why.
#[must_use]
#[allow(clippy::too_many_lines, reason = "each detail's check is a few lines")]
pub fn apply(text: &str, details: &str, lyrics: &str, model: &str) -> SongDraft {
    let Ok(answer) = serde_json::from_str::<Answer>(details) else {
        let mut song = copied::read(text);
        song.model_problem = Some("the language model's answer couldn't be read".into());
        return song;
    };
    let lines: Vec<&str> = text.lines().collect();
    let line = |n: usize| (1..=lines.len()).contains(&n).then(|| lines[n - 1].trim());
    let (mut song, traces) = read(text, &answer);
    let source = letters(text);
    let mut next = song.changes.iter().map(|c| c.id + 1).max().unwrap_or(0);

    // The title, kept only if the source has it.
    let title = answer.title.trim();
    let rules_title = song.title.text();
    if in_source(title, &source) && title != rules_title.trim() {
        song.title = if rules_title.trim().is_empty() {
            DraftLine::plain(title)
        } else if letters(rules_title.trim()) != letters(title) {
            // Another title altogether: one change, not a jumble of letters.
            let id = next;
            next += 1;
            song.changes.push(DraftChange {
                id,
                kind: DraftChangeKind::Title,
                model: true,
            });
            DraftLine {
                segments: vec![
                    DraftSegment {
                        text: rules_title.trim().to_owned(),
                        change: Some(id),
                        removed: true,
                    },
                    DraftSegment {
                        text: title.to_owned(),
                        change: Some(id),
                        removed: false,
                    },
                ],
            }
        } else {
            line_changes(
                rules_title.trim(),
                title,
                &mut next,
                &mut song.changes,
                true,
            )
        };
    }
    // Authors and topics, kept only if every one is in the source.
    let names = |names: &[String]| -> Option<Vec<String>> {
        let names: Vec<String> = names
            .iter()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .collect();
        (!names.is_empty() && names.iter().all(|name| in_source(name, &source))).then_some(names)
    };
    if let Some(authors) = names(&answer.authors) {
        // The lines they came from are used.
        for source in &mut song.source {
            let said = letters(&source.text);
            if !said.is_empty() && authors.iter().any(|name| said.contains(&letters(name))) {
                source.used = true;
            }
        }
        song.authors = authors;
    }
    if song.topics.is_empty()
        && let Some(topics) = names(&answer.topics)
    {
        song.topics = topics;
    }
    // Details the rules missed, copied from the line the model names.
    if song.ccli.is_none()
        && let Some(found) = line(answer.ccli_line)
    {
        let digits: String = found.chars().filter(char::is_ascii_digit).collect();
        song.ccli = (digits.len() >= 3).then_some(digits);
    }
    if song.key.is_none()
        && let Some(found) = line(answer.key_line)
    {
        song.key = copied::key(found.rsplit(':').next().unwrap_or(found));
    }
    if song.copyright.is_none() {
        song.copyright = line(answer.copyright_line)
            .filter(|found| !found.is_empty())
            .map(str::to_owned);
    }
    if song.publisher.is_none() {
        song.publisher = line(answer.publisher_line)
            .filter(|found| !found.is_empty())
            .map(str::to_owned);
    }
    for (n, found) in [
        (answer.ccli_line, song.ccli.is_some()),
        (answer.key_line, song.key.is_some()),
        (answer.copyright_line, song.copyright.is_some()),
        (answer.publisher_line, song.publisher.is_some()),
    ] {
        if found && let Some(source) = n.checked_sub(1).and_then(|n| song.source.get_mut(n)) {
            source.used = true;
        }
    }

    // The words: changes that keep every word. The answer has a line for
    // each line asked about, in step; when it isn't, each answer line goes
    // with the next line, in order, that says the same, and a line that
    // says something else is refused.
    let answer: Vec<String> = serde_json::from_str(lyrics).unwrap_or_default();
    let says = |n: usize, new: &str| {
        let (section, slide, at) = traces[n].at;
        same_words(&song.sections[section].slides[slide][at].text(), new)
    };
    let mut pairs: Vec<(usize, &str)> = Vec::new();
    let mut refused = 0;
    if answer.len() == traces.len()
        && answer
            .iter()
            .enumerate()
            .all(|(n, new)| says(n, new.trim()))
    {
        pairs.extend(answer.iter().enumerate().map(|(n, new)| (n, new.trim())));
    } else {
        let mut from = 0;
        for new in &answer {
            if let Some(n) = (from..traces.len()).find(|&n| says(n, new.trim())) {
                pairs.push((n, new.trim()));
                from = n + 1;
            } else {
                refused += 1;
            }
        }
    }
    let mut kept = 0;
    for (n, new) in pairs {
        let (section, slide, at) = traces[n].at;
        let old = song.sections[section].slides[slide][at].text();
        let new = untitled(old.trim(), new);
        if new.is_empty() || new == old.trim() {
            continue;
        }
        song.sections[section].slides[slide][at] =
            line_changes(old.trim(), &new, &mut next, &mut song.changes, false);
        kept += 1;
    }
    if kept == 0 && refused > 0 {
        song.model_problem =
            Some("the language model changed words, so its changes weren't used".into());
    }
    song.model = Some(model.to_owned());
    song
}

#[cfg(test)]
mod tests {
    use super::untitled;

    #[test]
    fn title_case_lines_go_back_to_the_sources_capitals() {
        assert_eq!(
            untitled(
                "and father how you brought us through",
                "And Father How You Brought Us Through,"
            ),
            "And Father how you brought us through,"
        );
        // Lines the model didn't write in title case stay as it wrote them.
        assert_eq!(
            untitled(
                "praise the lord praise the lord",
                "Praise the Lord, praise the Lord"
            ),
            "Praise the Lord, praise the Lord"
        );
        // A source in title case was already so.
        assert_eq!(untitled("It Is Well", "It Is Well,"), "It Is Well,");
    }

    use super::*;

    const PAGE: &str = "mazing Grace\nAuthors\nJohn NewtonJohn Rees\nSong Number\n22025\n\nAmazing Grace (Live)\nHillside Choir\n\nLyrics Click To Copy\nVerse 1\nAmazing grace how sweet the sound\nThat saved a wretch like me\nThemes\nGrace\nCopyrights Click To Copy\nPublic Domain\n";

    fn first_line(song: &SongDraft) -> &DraftLine {
        &song.sections[0].slides[0][0]
    }

    #[test]
    fn commas_and_a_title_from_the_album_list() {
        let answer = serde_json::json!({
            "title": "Amazing Grace",
            "authors": ["John Newton", "John Rees"],
            "topics": ["Grace"],
            "ccli_line": 5, "key_line": 0, "copyright_line": 17, "publisher_line": 0,
            "words_first_line": 11, "words_last_line": 13
        });
        let lines = lyric_lines(PAGE, &answer.to_string());
        assert_eq!(
            lines,
            [
                "Amazing grace how sweet the sound",
                "That saved a wretch like me"
            ]
        );
        let lyrics = r#"["Amazing grace, how sweet the sound", "That saved a wretch like me"]"#;
        let song = apply(PAGE, &answer.to_string(), lyrics, "Phi-4-mini");
        assert_eq!(song.title.text(), "Amazing Grace");
        assert_eq!(
            song.changes
                .iter()
                .filter(|c| c.kind == DraftChangeKind::Title)
                .count(),
            1
        );
        let line = first_line(&song);
        assert_eq!(line.text(), "Amazing grace, how sweet the sound");
        let comma = line.segments.iter().find(|s| s.change.is_some()).unwrap();
        assert_eq!(comma.text, ",");
        let change = song
            .changes
            .iter()
            .find(|c| Some(c.id) == comma.change)
            .unwrap();
        assert_eq!(change.kind, DraftChangeKind::Punctuation);
        assert!(change.model);
        // Undone, the line is the source's again.
        let mut undone = line.clone();
        undone.toggle(change.id);
        assert_eq!(undone.text(), "Amazing grace how sweet the sound");
        assert_eq!(song.model.as_deref(), Some("Phi-4-mini"));
        assert_eq!(song.model_problem, None);
    }

    #[test]
    fn new_words_are_refused_and_details_are_never_retyped() {
        let answer = serde_json::json!({
            "title": "Glorious Grace",
            "authors": ["Isaac Watts"],
            "topics": [],
            "ccli_line": 0, "key_line": 0, "copyright_line": 0, "publisher_line": 0,
            "words_first_line": 0, "words_last_line": 0
        });
        let lyrics = r#"["Amazing love, how sweet the sound", "That saved a wretch like me"]"#;
        let song = apply(PAGE, &answer.to_string(), lyrics, "Phi-4-mini");
        assert_eq!(
            song.title.text(),
            "mazing Grace",
            "a title not in the source is refused"
        );
        assert_eq!(song.authors, ["John Newton", "John Rees"]);
        assert_eq!(
            first_line(&song).text(),
            "Amazing grace how sweet the sound"
        );
        assert_eq!(song.copyright.as_deref(), Some("Public Domain"));
        assert!(song.model_problem.is_some());
    }

    #[test]
    fn spelling_for_the_language() {
        assert!(same_words("Our Savior and King", "Our Saviour and King"));
        assert!(same_words("I realize", "I realise,"));
        assert!(!same_words("Our Savior", "Our Saviour King"));
        assert!(!same_words("grace", "glory"));
        assert!(same_words("come thru Jesus", "Come through Jesus"));
        let mut next = 0;
        let mut changes = Vec::new();
        let line = line_changes("Our Savior", "Our Saviour", &mut next, &mut changes, false);
        assert_eq!(line.text(), "Our Saviour");
        assert_eq!(changes[0].kind, DraftChangeKind::Spelling);
        // A word spelt another way changes whole; capitals letter by letter.
        let line = line_changes(
            "come thru jesus",
            "Come through Jesus",
            &mut next,
            &mut changes,
            false,
        );
        let paired: Vec<(&str, bool)> = line
            .segments
            .iter()
            .filter(|s| s.change.is_some())
            .map(|s| (s.text.as_str(), s.removed))
            .collect();
        assert_eq!(
            paired,
            [
                ("c", true),
                ("C", false),
                ("thru", true),
                ("through", false),
                ("j", true),
                ("J", false)
            ]
        );
    }

    #[test]
    fn a_line_answer_out_of_step_is_matched_by_its_words() {
        let answer = serde_json::json!({"title": "Amazing Grace", "words_first_line": 11, "words_last_line": 13});
        // One line left out, and a line that isn't in the song.
        let lyrics = r#"["That saved a wretch like me.", "Privacy policy"]"#;
        let song = apply(PAGE, &answer.to_string(), lyrics, "Phi-4-mini");
        assert_eq!(
            first_line(&song).text(),
            "Amazing grace how sweet the sound"
        );
        assert_eq!(
            song.sections[0].slides[0][1].text(),
            "That saved a wretch like me."
        );
        assert_eq!(song.model_problem, None);
    }

    #[test]
    fn an_unreadable_answer_keeps_the_rules_song() {
        let song = apply(PAGE, "not json", "[]", "Phi-4-mini");
        assert_eq!(song.title.text(), "mazing Grace");
        assert!(song.model_problem.is_some());
    }
}
