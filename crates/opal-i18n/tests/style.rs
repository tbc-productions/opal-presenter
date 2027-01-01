//! House style for every string shown to users (AGENTS.md: Australian
//! English, plain words). Checked on the en-AU Fluent files, so a new
//! string that slips is caught in CI rather than by a church.

use std::path::PathBuf;

/// American spellings and their Australian forms. Words are matched whole
/// and without regard to case.
const SPELLINGS: &[(&str, &str)] = &[
    ("color", "colour"),
    ("colors", "colours"),
    ("colored", "coloured"),
    ("favorite", "favourite"),
    ("favorites", "favourites"),
    ("center", "centre"),
    ("centered", "centred"),
    ("gray", "grey"),
    ("organize", "organise"),
    ("organized", "organised"),
    ("recognize", "recognise"),
    ("recognized", "recognised"),
    ("realize", "realise"),
    ("customize", "customise"),
    ("customized", "customised"),
    ("minimize", "minimise"),
    ("maximize", "maximise"),
    ("synchronize", "synchronise"),
    ("finalize", "finalise"),
    ("prioritize", "prioritise"),
    ("canceled", "cancelled"),
    ("canceling", "cancelling"),
    ("behavior", "behaviour"),
    ("catalog", "catalogue"),
    ("analyze", "analyse"),
    ("dialog", "dialogue"),
    ("license", "licence"),
    ("labeled", "labelled"),
    ("modeled", "modelled"),
    ("traveled", "travelled"),
    ("program", "programme (or app)"),
];

/// Names that keep their capitals inside a sentence-case label: products,
/// formats, people, Bible versions, keys, and Opal's own named places
/// (the Preview and Live panels, the Settings window). Phrases are taken
/// out of a label before its words are checked.
const PROPER_PHRASES: &[&str] = &[
    "Opal Presenter",
    "Opal Library",
    "Presenter View",
    "Page Up",
    "Page Down",
    "Berean Standard Bible",
    "World English Bible",
    "King James Version",
    // The sample song's writers (sample.ftl, the setup's credit).
    "Eleanor Hull",
    "Mary Elizabeth Byrne",
    "File Explorer",
    // The one command for both, named as the owner asked (round 4).
    "Find & Replace",
    // File formats, named as their makers write them.
    "OpenDocument Presentation",
    "SongShow Plus",
    // The paper size, as print dialogs name it.
    "US Letter",
    // CCLI's name for a church's licence, in the song footer as the owner
    // asked (round 7).
    "CCLI Licence",
    // SongSelect's Lyrics tab, after its icon (X).
    "X Lyrics",
];
const PROPER_WORDS: &[&str] = &[
    "Opal",
    "Opal’s",
    "Bible",
    "Bibles",
    "Bible’s",
    "English",
    "SongSelect",
    "Zefania",
    "PowerPoint",
    "OpenLyrics",
    "OpenDocument",
    "OpenLP",
    "OpenSong",
    "ChordPro",
    "Keynote",
    "Impress",
    "LibreOffice",
    "PDFs",
    "WebSocket",
    "Finder",
    "Explorer",
    "Microsoft",
    // Windows 11’s backdrop material, Microsoft’s name for it.
    "Mica",
    "John",
    "Hz",
    "Latin",
    "Re",
    "Mi",
    // A chord, as an example of one to type.
    "Am7",
    "Preview",
    "Live",
    "Settings",
    // An item's History page, named as Preview and Live are.
    "History",
];

/// A capitalised word after the first in a short label (one with no
/// sentence in it), other than a proper noun: labels are in sentence case.
fn title_case_word(text: &str) -> Option<String> {
    if [". ", "! ", "? "].iter().any(|end| text.contains(end)) || text.ends_with(['.', '!', '?']) {
        return None;
    }
    let mut text = text.to_owned();
    for phrase in PROPER_PHRASES {
        text = text.replace(phrase, "X");
    }
    // Each part after a separator (`·`, `›`, `:` or a dash) starts afresh.
    for part in text.split(['·', '›', ':', '–', '—', '(', '“']) {
        let words = part.split(|c: char| !(c.is_alphanumeric() || c == '’' || c == '-'));
        for word in words.filter(|w| !w.is_empty()).skip(1) {
            let mut chars = word.chars();
            let first_upper = chars.next().is_some_and(char::is_uppercase);
            let all_upper = word.chars().all(|c| !c.is_lowercase());
            if first_upper && !all_upper && !PROPER_WORDS.contains(&word) {
                return Some(word.to_owned());
            }
        }
    }
    None
}

fn ftl_files() -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../i18n/en-AU");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "ftl"))
        .collect();
    files.sort();
    files
}

/// The text people see on a line: what follows `=` on a message or
/// attribute line, or a continuation line. Comments and blank lines have
/// none.
fn shown(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    if line.starts_with(' ') {
        // An attribute (`.description = …`), a variant (`[one] …`) or a
        // continuation of the text above.
        if let Some(rest) = trimmed.strip_prefix('.') {
            return rest.split_once(" = ").map(|(_, text)| text);
        }
        if trimmed.starts_with('[') || trimmed.starts_with("*[") {
            return trimmed.split_once(']').map(|(_, text)| text);
        }
        if trimmed.starts_with('}') {
            return None;
        }
        return Some(trimmed);
    }
    line.split_once(" = ").map(|(_, text)| text)
}

/// The text with each Fluent placeable (`{ $name }`, a selector) standing
/// as the word `X`.
fn words(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '{' => {
                if depth == 0 {
                    out.push('X');
                }
                depth += 1;
            }
            '}' => depth -= 1,
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Whether `text` writes seconds as “s” after a number (“8 s”, “8s”).
fn seconds_as_s(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars.iter().enumerate().any(|(at, c)| {
        if !c.is_ascii_digit() {
            return false;
        }
        let mut next = at + 1;
        if matches!(chars.get(next), Some(' ' | '\u{a0}' | '\u{202f}')) {
            next += 1;
        }
        chars.get(next) == Some(&'s')
            && chars
                .get(next + 1)
                .is_none_or(|after| !after.is_alphanumeric())
    })
}

#[test]
fn seconds_are_written_sec() {
    assert!(seconds_as_s("8 s"));
    assert!(seconds_as_s("Each for 12s."));
    assert!(!seconds_as_s("8 sec"));
    assert!(!seconds_as_s("3 songs"));
    assert!(!seconds_as_s("Psalm 23"));
}

#[test]
fn interface_text_keeps_the_house_style() {
    let mut problems = Vec::new();
    for file in ftl_files() {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&file).unwrap();
        for (n, line) in text.lines().enumerate() {
            let at = format!("{name}:{}", n + 1);
            if line.ends_with(' ') || line.ends_with('\t') {
                problems.push(format!("{at}: trailing space"));
            }
            let Some(shown) = shown(line) else { continue };
            let plain = words(shown);
            let chars: Vec<char> = plain.chars().collect();
            for window in chars.windows(3) {
                if window[1] == '\'' && window[0].is_alphabetic() && window[2].is_alphabetic() {
                    problems.push(format!("{at}: use ’ for apostrophes, not '"));
                    break;
                }
            }
            if plain.contains("...") {
                problems.push(format!("{at}: use … rather than three full stops"));
            }
            if plain.contains("  ") {
                problems.push(format!("{at}: two spaces in a row"));
            }
            if plain
                .to_lowercase()
                .split(|c: char| !c.is_alphabetic())
                .any(|w| w == "please")
            {
                problems.push(format!("{at}: say what to do without “please”"));
            }
            if seconds_as_s(&plain) {
                problems.push(format!("{at}: write seconds as “sec”, not “s”"));
            }
            // Book names and the sample hymn's words keep their own capitals.
            if !matches!(name.as_str(), "bible-books.ftl" | "sample.ftl")
                && let Some(word) = title_case_word(&plain)
            {
                problems.push(format!(
                    "{at}: write labels in sentence case: “{word}” is capitalised"
                ));
            }
            for word in plain.split(|c: char| !c.is_alphabetic()) {
                let lower = word.to_lowercase();
                if let Some((_, australian)) = SPELLINGS.iter().find(|(us, _)| *us == lower) {
                    problems.push(format!("{at}: “{word}” is American; write “{australian}”"));
                }
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// One string people see: a message, an attribute or a variant, with its
/// continuation lines joined, and whether a `# Long:` comment above it
/// gives a reason to run over its budget.
struct Shown {
    at: String,
    key: String,
    text: String,
    long_ok: bool,
}

/// Every string in a Fluent file, in order.
fn strings(name: &str, text: &str) -> Vec<Shown> {
    let mut out: Vec<Shown> = Vec::new();
    let mut message = String::new();
    let mut long_ok = false;
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            if trimmed
                .trim_start_matches('#')
                .trim_start()
                .starts_with("Long:")
            {
                long_ok = true;
            }
            continue;
        }
        if trimmed.is_empty() {
            long_ok = false;
            continue;
        }
        let Some(text) = shown(line) else { continue };
        let at = format!("{name}:{}", n + 1);
        if !line.starts_with(' ') {
            line.split_once(" = ")
                .map_or("", |(id, _)| id)
                .clone_into(&mut message);
            out.push(Shown {
                at,
                key: message.clone(),
                text: text.to_owned(),
                long_ok,
            });
        } else if let Some(rest) = trimmed.strip_prefix('.') {
            let attr = rest.split_once(" = ").map_or("", |(id, _)| id);
            out.push(Shown {
                at,
                key: format!("{message}.{attr}"),
                text: text.to_owned(),
                long_ok,
            });
        } else if trimmed.starts_with('[') || trimmed.starts_with("*[") {
            out.push(Shown {
                at,
                key: message.clone(),
                text: text.to_owned(),
                long_ok,
            });
        } else if let Some(last) = out.last_mut() {
            last.text.push(' ');
            last.text.push_str(text);
        }
    }
    out
}

/// How many words a string has, a placeable counting as one.
fn word_count(text: &str) -> usize {
    words(text).split_whitespace().count()
}

/// The writing guide's ceilings (docs/design/writing.md): a command's
/// description is one short sentence; nothing else runs past a help tip's
/// 25 words. A `# Long:` comment above a string says why it needs more.
#[test]
fn interface_text_is_short() {
    let mut problems = Vec::new();
    for file in ftl_files() {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        // Book names and the sample song and passage are content, not copy.
        if matches!(name.as_str(), "bible-books.ftl" | "sample.ftl") {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for s in strings(&name, &text) {
            if s.long_ok {
                continue;
            }
            let count = word_count(&s.text);
            let limit = if s.key.ends_with(".description") {
                15
            } else {
                25
            };
            if count > limit {
                problems.push(format!(
                    "{}: {} has {count} words; the limit is {limit} (cut it, or give a reason in a “# Long:” comment)",
                    s.at, s.key
                ));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// Phrases the writing guide rules out.
const BANNED: &[(&str, &str)] = &[
    ("successfully", "cut it: “Changes saved”"),
    ("oops", "say what failed and what to do"),
    ("are you sure", "name the action and the object"),
    ("opal’s own", "say “Default”"),
    ("opal hit", "say what failed"),
    ("opal ran into", "say what failed"),
    ("custom slides", "say “Slides”"),
    ("screen shape", "say “aspect ratio”"),
    ("shape of screen", "say “aspect ratio”"),
];

#[test]
fn interface_text_avoids_banned_phrases() {
    let mut problems = Vec::new();
    for file in ftl_files() {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        if matches!(name.as_str(), "bible-books.ftl" | "sample.ftl") {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        for s in strings(&name, &text) {
            // Padded with spaces so a phrase matches whole words only
            // (“oops” is not in “loops”).
            let lower: String = words(&s.text)
                .to_lowercase()
                .replace('\'', "’")
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == '’' {
                        c
                    } else {
                        ' '
                    }
                })
                .collect();
            let lower = format!(
                " {} ",
                lower.split_whitespace().collect::<Vec<_>>().join(" ")
            );
            for (phrase, fix) in BANNED {
                if lower.contains(&format!(" {phrase} ")) {
                    problems.push(format!("{}: “{phrase}”: {fix}", s.at));
                }
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}
