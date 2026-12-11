//! CCLI SongSelect files: the plain-text lyrics export (`.txt`) and the
//! older `.usr` import file.
//!
//! **Text export.** The first line is the title. Sections follow, each a
//! heading line (`Verse 1`, `Chorus`, `Bridge`) and its lines, separated by
//! blank lines. The footer starts at `CCLI Song # <number>`, followed by
//! copyright lines, the terms-of-use line and the church's `CCLI License #`.
//! The authors come either on the line straight after `CCLI Song #`,
//! separated by `|` (older exports), or in a paragraph of their own just
//! before it, separated by commas (current exports). Chord sheets with
//! chords on the line above the lyrics are read too.
//!
//! **`.usr` file.** An INI-style file: `[File]` with `Type=SongSelect Import
//! File`, then a section such as `[S A12345]` whose number is the CCLI song
//! number, with `Title=`, `Author=` (`Last, First` names separated by `|`),
//! `Copyright=`, `Admin=`, `Themes=`, `Keys=`, `Fields=` (section names) and
//! `Words=` (section texts). In the last three, `/t` separates entries and,
//! in `Words`, `/n` separates lines.

use opal_model::{SectionType, Slide};

use crate::decode::{decode, lines};
use crate::draft::{Draft, DraftKind, DraftSection, section_code, section_word, type_letter};
use crate::inline::{LineBuilder, is_chord_line, merge_chord_line};
use crate::notice::Notice;
use crate::{Format, ImportOutput, Importer, TextFormat, meta};

pub(crate) fn detect_usr(extension: &str, lower: &str) -> bool {
    extension == "usr"
        || lower.contains("type=songselect import file")
        || (lower.contains("[file]") && lower.contains("[s "))
}

pub(crate) fn detect_text(extension: &str, lower: &str) -> bool {
    matches!(extension, "txt" | "")
        && (lower.contains("ccli song #")
            || lower.contains("ccli song no")
            || lower.contains("www.ccli.com")
            || lower.contains("songselect"))
}

/// Imports SongSelect's plain-text export.
pub fn import_text(importer: &mut Importer, bytes: &[u8], source: &str) -> ImportOutput {
    let mut out = ImportOutput::default();
    let decoded = decode(bytes);
    let mut draft = Draft::new(DraftKind::Song);
    if let Some(encoding) = decoded.guessed {
        draft.warn(
            None,
            Notice::EncodingGuessed {
                encoding: encoding.to_owned(),
            },
        );
    }
    let all: Vec<&str> = lines(&decoded.text).collect();
    let footer = all
        .iter()
        .position(|line| is_ccli_line(line))
        .unwrap_or(all.len());
    let mut body = all[..footer]
        .iter()
        .copied()
        .skip_while(|l| l.trim().is_empty());
    if let Some(title) = body.next() {
        draft.add_title(title);
    }
    let mut body: Vec<&str> = body.collect();
    if !footer_names_authors(&all[footer..])
        && let Some(authors) = take_authors_paragraph(&mut body)
    {
        for author in authors.split([',', '|']) {
            draft.add_author(author, None);
        }
    }
    read_body(&mut draft, body);
    read_footer(&mut draft, &all[footer..]);
    draft.finish(
        importer,
        Format::File(TextFormat::SongSelectText),
        source,
        None,
        &mut out,
    );
    out
}

/// Whether the footer's line after `CCLI Song #` names the authors, as in
/// older exports, rather than starting the copyright.
fn footer_names_authors(footer: &[&str]) -> bool {
    footer
        .iter()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .nth(1)
        .is_some_and(|line| !is_copyright(line) && !is_boilerplate(line))
}

/// Takes the authors from the end of `body`, where current exports put
/// them: one line in a paragraph of its own, after the last section.
fn take_authors_paragraph<'a>(body: &mut Vec<&'a str>) -> Option<&'a str> {
    while body.last().is_some_and(|l| l.trim().is_empty()) {
        body.pop();
    }
    let last = body.len().checked_sub(1)?;
    let line = body[last];
    let own_paragraph = last > 0 && body[last - 1].trim().is_empty();
    if !own_paragraph || heading(line).is_some() || is_chord_line(line) {
        return None;
    }
    body.truncate(last);
    Some(line)
}

fn is_copyright(line: &str) -> bool {
    let lower = line.to_lowercase();
    line.starts_with('©') || lower.starts_with("copyright") || lower.contains("public domain")
}

/// The terms-of-use and licence lines, which name no one.
fn is_boilerplate(line: &str) -> bool {
    let lower = line.to_lowercase();
    lower.starts_with("for use solely")
        || lower.starts_with("note:")
        || lower.contains("all rights reserved. www.ccli.com")
        || lower.starts_with("ccli licen")
}

fn is_ccli_line(line: &str) -> bool {
    let lower = line.trim().to_lowercase();
    lower.starts_with("ccli song #") || lower.starts_with("ccli song no")
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

/// A heading such as `Verse 1`, `Chorus`, `Pre-Chorus 2`, `Bridge (x2)`.
fn heading(line: &str) -> Option<(SectionType, Option<String>)> {
    let text = line.trim();
    let text = text.split_once(" (").map_or(text, |(head, _)| head).trim();
    if text.chars().count() < 3 || text.len() > 24 {
        return None;
    }
    let split = text
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(text.len());
    section_word(text[..split].trim())?;
    section_code(text)
}

struct Builder {
    counts: Vec<(SectionType, u32)>,
}

impl Builder {
    fn name(&mut self, section_type: &SectionType) -> String {
        let count = if let Some((_, n)) = self.counts.iter_mut().find(|(t, _)| t == section_type) {
            *n += 1;
            *n
        } else {
            self.counts.push((section_type.clone(), 1));
            1
        };
        format!("{}{count}", type_letter(section_type))
    }
}

fn read_body(draft: &mut Draft, body: Vec<&str>) {
    let mut names = Builder { counts: Vec::new() };
    let mut current: Option<DraftSection> = None;
    let mut slide = Slide::new();
    let mut pending_chords: Option<&str> = None;
    let mut after_blank = true;
    let flush_chords = |pending: &mut Option<&str>, slide: &mut Slide| {
        if let Some(chords) = pending.take() {
            let mut builder = LineBuilder::new();
            merge_chord_line(&mut builder, chords, "");
            slide.push(builder.finish());
        }
    };
    let end_section = |draft: &mut Draft, current: &mut Option<DraftSection>, slide: &mut Slide| {
        if let Some(mut section) = current.take() {
            if !slide.is_empty() {
                section.slides.push(std::mem::take(slide));
            }
            draft.add_section(section);
        }
    };
    for line in body {
        if line.trim().is_empty() {
            flush_chords(&mut pending_chords, &mut slide);
            if let Some(section) = &mut current
                && !slide.is_empty()
            {
                section.slides.push(std::mem::take(&mut slide));
            }
            after_blank = true;
            continue;
        }
        if after_blank && let Some((section_type, number)) = heading(line) {
            flush_chords(&mut pending_chords, &mut slide);
            end_section(draft, &mut current, &mut slide);
            current = Some(DraftSection {
                name: names.name(&section_type),
                section_type,
                number,
                label: Some(line.trim().to_owned()),
                slides: Vec::new(),
            });
            after_blank = false;
            continue;
        }
        after_blank = false;
        if is_chord_line(line) {
            flush_chords(&mut pending_chords, &mut slide);
            pending_chords = Some(line);
            continue;
        }
        if current.is_none() {
            // Lyrics with no heading are a verse.
            let name = names.name(&SectionType::Verse);
            let number = name[1..].to_owned();
            current = Some(DraftSection {
                name,
                section_type: SectionType::Verse,
                number: Some(number),
                label: None,
                slides: Vec::new(),
            });
        }
        let mut builder = LineBuilder::new();
        match pending_chords.take() {
            Some(chords) => merge_chord_line(&mut builder, chords, line),
            None => builder.text(line),
        }
        slide.push(builder.finish());
    }
    flush_chords(&mut pending_chords, &mut slide);
    end_section(draft, &mut current, &mut slide);
}

fn read_footer(draft: &mut Draft, footer: &[&str]) {
    let mut lines = footer.iter().map(|l| l.trim()).filter(|l| !l.is_empty());
    let Some(first) = lines.next() else {
        return;
    };
    draft.ccli = Some(digits(first));
    let mut copyright = Vec::new();
    let mut authors_read = false;
    for line in lines {
        if line.to_lowercase().starts_with("ccli licen") {
            draft.set_other("ccli-licence", &digits(line));
            continue;
        }
        if is_boilerplate(line) {
            continue;
        }
        if !authors_read && !is_copyright(line) {
            for author in line.split('|') {
                draft.add_author(author, None);
            }
            authors_read = true;
            continue;
        }
        authors_read = true;
        copyright.push(line.to_owned());
    }
    if !copyright.is_empty() {
        draft.copyright = Some(copyright.join("; "));
    }
}

/// Imports a SongSelect `.usr` file.
pub fn import_usr(importer: &mut Importer, bytes: &[u8], source: &str) -> ImportOutput {
    let mut out = ImportOutput::default();
    let decoded = decode(bytes);
    let mut draft = Draft::new(DraftKind::Song);
    if let Some(encoding) = decoded.guessed {
        draft.warn(
            None,
            Notice::EncodingGuessed {
                encoding: encoding.to_owned(),
            },
        );
    }
    let mut fields: Vec<String> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    for line in lines(&decoded.text) {
        let line = line.trim();
        if let Some(header) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            // `[S A12345]`: the letter is part of the record's name, the
            // digits are the CCLI number.
            if let Some(number) = header
                .strip_prefix("S ")
                .or_else(|| header.strip_prefix("s "))
            {
                let number = number.trim();
                let number = number
                    .strip_prefix(|c: char| c.is_ascii_alphabetic())
                    .unwrap_or(number);
                if !number.is_empty() {
                    draft.ccli = Some(number.to_owned());
                }
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim().to_ascii_lowercase().as_str() {
            "type" | "version" => {}
            "title" => draft.add_title(value),
            "author" => {
                for author in value.split('|') {
                    draft.add_author(&first_last(author), None);
                }
            }
            "copyright" => draft.copyright = Some(value.to_owned()),
            "admin" => draft.set_meta(meta::PUBLISHER, value),
            "themes" => {
                for theme in value.split("/t") {
                    draft.add_topic(theme);
                }
            }
            "keys" => {
                let mut keys = value.split("/t").map(str::trim).filter(|k| !k.is_empty());
                draft.key = keys.next().map(str::to_owned);
                for other in keys {
                    draft.set_other("keys", other);
                }
            }
            "ccli" | "ccli number" | "song number" => draft.ccli = Some(value.to_owned()),
            "fields" => fields = value.split("/t").map(str::to_owned).collect(),
            "words" => words = value.split("/t").map(str::to_owned).collect(),
            other => draft.set_other(other, value),
        }
    }
    usr_sections(&mut draft, &fields, &words);
    draft.finish(
        importer,
        Format::File(TextFormat::SongSelectUsr),
        source,
        None,
        &mut out,
    );
    out
}

/// The `.usr` file's sections: `Fields` names them, `Words` holds their
/// text.
fn usr_sections(draft: &mut Draft, fields: &[String], words: &[String]) {
    let mut names = Builder { counts: Vec::new() };
    for (index, text) in words.iter().enumerate() {
        let label = fields
            .get(index)
            .map(|f| f.trim())
            .filter(|f| !f.is_empty());
        let (section_type, number) = match label.map(|l| (l, heading(l))) {
            Some((_, Some(code))) => code,
            Some((label, None)) => {
                draft.warn(
                    Some("/content/sections"),
                    Notice::UnknownSectionType {
                        value: label.to_owned(),
                    },
                );
                (SectionType::Other, None)
            }
            None => (SectionType::Verse, None),
        };
        let mut slides = vec![Slide::new()];
        for line in text.split("/n") {
            if line.trim().is_empty() {
                slides.push(Slide::new());
                continue;
            }
            let mut builder = LineBuilder::new();
            builder.text(line);
            if let Some(slide) = slides.last_mut() {
                slide.push(builder.finish());
            }
        }
        draft.add_section(DraftSection {
            name: names.name(&section_type),
            section_type,
            number,
            label: label.map(str::to_owned),
            slides,
        });
    }
}

/// `Newton, John` as `John Newton`.
fn first_last(name: &str) -> String {
    match name.split_once(',') {
        Some((last, first)) if !first.contains(',') => {
            format!("{} {}", first.trim(), last.trim())
        }
        _ => name.trim().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings() {
        assert_eq!(
            heading("Verse 1"),
            Some((SectionType::Verse, Some("1".into())))
        );
        assert_eq!(heading("Chorus"), Some((SectionType::Chorus, None)));
        assert_eq!(heading("Bridge (x2)"), Some((SectionType::Bridge, None)));
        assert_eq!(heading("Amazing grace how sweet"), None);
    }

    #[test]
    fn names() {
        assert_eq!(first_last("Newton, John"), "John Newton");
        assert_eq!(first_last("John Newton"), "John Newton");
    }
}
