//! OpenSong song files (<https://opensong.org/development/file-formats/>).
//!
//! An OpenSong song is an XML file with a `<song>` root, usually without an
//! extension. What its documentation describes is read:
//!
//! - `<title>`, `<author>`, `<copyright>`, `<ccli>`, `<key>`, `<tempo>` and
//!   `<aka>` (another title) go to the core fields; `<theme>` and
//!   `<alttheme>` become topics. `<presentation>`, the order to show the
//!   sections in, becomes the default variation when every name in it is a
//!   section of the song. The other fields (`<hymn_number>`, `<capo>`,
//!   `<timesig>`, `<key_line>`, `<user1>` to `<user3>`, `<style>`) are kept
//!   as `opal.import` metadata.
//! - In `<lyrics>`, a name in square brackets starts a section: `V`
//!   (verse), `1` to `9` (numbered verses), `C` (chorus), `B` (bridge), `P`
//!   (pre-chorus) and `T` (tag), with a number after the letter if there is
//!   one (`V2`). Lyric lines start with a space, and chord lines with a
//!   full stop: chords are placed into the lyric line below by column.
//!   `||` starts a new slide part way through a section.
//! - Lines that start with anything else are not described by the
//!   documentation. Their text is kept as lyrics and the song says so.

use std::collections::BTreeSet;

use opal_model::{Line, SectionType};
use roxmltree::Node;

use crate::decode::{decode, lines};
use crate::draft::{Draft, DraftKind, DraftSection, normalise_key, section_word, split_order};
use crate::inline::{LineBuilder, merge_chord_line};
use crate::notice::{Notice, SkipReason, Skipped};
use crate::{Format, ImportOutput, Importer, TextFormat};

const FORMAT: Format = Format::File(TextFormat::OpenSong);

/// Whether a file's start looks like an OpenSong song: a `<song>` root with
/// lyrics and at least one field only OpenSong uses.
pub(crate) fn detect(lower: &str) -> bool {
    let start = lower.trim_start_matches('\u{feff}').trim_start();
    let root = start.starts_with("<song")
        || (start.starts_with("<?xml") && start.contains("<song>") || start.contains("<song "));
    root && lower.contains("<lyrics")
        && [
            "<presentation",
            "<hymn_number",
            "<key_line",
            "<alttheme",
            "<user1",
            "<aka",
        ]
        .iter()
        .any(|field| lower.contains(field))
}

/// Imports one OpenSong song file.
pub fn import(importer: &mut Importer, bytes: &[u8], source: &str) -> ImportOutput {
    let mut out = ImportOutput::default();
    let decoded = decode(bytes);
    let doc = match roxmltree::Document::parse(&decoded.text) {
        Ok(doc) => doc,
        Err(error) => {
            out.skipped.push(Skipped {
                source: source.to_owned(),
                item: None,
                reason: SkipReason::InvalidXml {
                    problem: error.to_string(),
                },
            });
            return out;
        }
    };
    let root = doc.root_element();
    if root.tag_name().name() != "song" {
        out.skipped.push(Skipped {
            source: source.to_owned(),
            item: None,
            reason: SkipReason::WrongFormat {
                expected: "OpenSong".to_owned(),
            },
        });
        return out;
    }
    let mut draft = Draft::new(DraftKind::Song);
    if let Some(encoding) = decoded.guessed {
        draft.warn(
            None,
            Notice::EncodingGuessed {
                encoding: encoding.to_owned(),
            },
        );
    }
    let order = read_fields(root, &mut draft);
    if let Some(lyrics) = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "lyrics")
    {
        read_lyrics(&raw_text(lyrics), &mut draft);
    }
    if let Some(order) = order.filter(|o| !o.trim().is_empty()) {
        apply_order(&order, &mut draft);
    }
    draft.finish(importer, FORMAT, source, None, &mut out);
    out
}

/// Reads every field but the lyrics; returns the presentation order.
fn read_fields(root: Node<'_, '_>, draft: &mut Draft) -> Option<String> {
    let mut order = None;
    for child in root.children().filter(Node::is_element) {
        let value = text_of(child);
        match child.tag_name().name() {
            "title" => draft.title = value,
            "author" => {
                for name in split_authors(&value) {
                    draft.add_author(name, None);
                }
            }
            "copyright" => {
                if !value.is_empty() {
                    draft.copyright = Some(value);
                }
            }
            "ccli" => {
                if value.chars().all(|c| c.is_ascii_digit()) {
                    if !value.is_empty() {
                        draft.ccli = Some(value);
                    }
                } else {
                    draft.warn(
                        Some("/core/ccli"),
                        Notice::InvalidCcli {
                            value: value.clone(),
                        },
                    );
                    draft.set_other("ccli", &value);
                }
            }
            "key" => {
                if let Some(key) = normalise_key(&value) {
                    draft.key = Some(key);
                } else if !value.is_empty() {
                    draft.warn(
                        Some("/core/key"),
                        Notice::InvalidKey {
                            value: value.clone(),
                        },
                    );
                    draft.set_other("key", &value);
                }
            }
            "tempo" => {
                if !value.is_empty() {
                    draft.tempo = Some(value);
                }
            }
            "aka" => {
                if !value.is_empty() {
                    draft.add_title(&value);
                }
            }
            "theme" | "alttheme" => {
                for topic in value.split(';') {
                    draft.add_topic(topic);
                }
            }
            "presentation" => order = Some(value),
            "lyrics" => {}
            other => {
                let attributes: Vec<String> = child
                    .attributes()
                    .map(|a| format!("{}={}", a.name(), a.value()))
                    .collect();
                let kept = if attributes.is_empty() {
                    value
                } else if value.is_empty() {
                    attributes.join(" ")
                } else {
                    format!("{value} ({})", attributes.join(" "))
                };
                draft.set_other(other, &kept);
            }
        }
    }
    order
}

/// An element's text with spaces collapsed, for one-line fields.
fn text_of(node: Node<'_, '_>) -> String {
    raw_text(node)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// An element's text exactly as written, for the lyrics.
fn raw_text(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect()
}

/// Splits an author field into names: commas, semicolons, `&` and "and".
fn split_authors(value: &str) -> impl Iterator<Item = &str> {
    value
        .split([',', ';', '&'])
        .flat_map(|part| part.split(" and "))
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// The type and number of a section from its name in square brackets.
fn section_of(name: &str) -> (SectionType, Option<String>, bool) {
    let name = name.trim();
    // A digit alone is a numbered verse.
    if !name.is_empty() && name.chars().all(|c| c.is_ascii_digit()) {
        return (SectionType::Verse, Some(name.to_owned()), true);
    }
    let split = name
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(name.len());
    let (word, number) = name.split_at(split);
    let number = (!number.trim().is_empty()).then(|| number.trim().to_owned());
    match section_word(word) {
        Some(section_type) => (section_type, number, true),
        None => (SectionType::Other, number, false),
    }
}

/// The section being read.
struct Reading {
    name: String,
    section_type: SectionType,
    number: Option<String>,
    label: Option<String>,
    slides: Vec<Vec<Line>>,
}

impl Reading {
    fn new(name: &str) -> Self {
        let (section_type, number, known) = section_of(name);
        Self {
            name: name.trim().to_owned(),
            section_type,
            number,
            // A name Opal doesn't know is kept as the section's label.
            label: (!known).then(|| name.trim().to_owned()),
            slides: vec![Vec::new()],
        }
    }

    fn line(&mut self, line: Line) {
        if let Some(slide) = self.slides.last_mut() {
            slide.push(line);
        }
    }

    fn new_slide(&mut self) {
        if self.slides.last().is_some_and(|slide| !slide.is_empty()) {
            self.slides.push(Vec::new());
        }
    }

    fn finish(self, draft: &mut Draft) {
        if self.slides.iter().all(Vec::is_empty) {
            return;
        }
        draft.add_section(DraftSection {
            name: self.name,
            section_type: self.section_type,
            number: self.number,
            label: self.label,
            slides: self.slides,
        });
    }
}

fn read_lyrics(text: &str, draft: &mut Draft) {
    let mut current: Option<Reading> = None;
    let mut chords: Option<String> = None;
    let mut unknown_markers = BTreeSet::new();
    let mut unknown_sections = BTreeSet::new();
    for raw in lines(text) {
        let raw = raw.trim_end();
        if let Some(name) = raw
            .trim_start()
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            if let Some(reading) = current.take() {
                reading.finish(draft);
            }
            let reading = Reading::new(name);
            if reading.label.is_some() {
                unknown_sections.insert(name.trim().to_owned());
            }
            current = Some(reading);
            chords = None;
            continue;
        }
        let Some(first) = raw.chars().next() else {
            continue;
        };
        let reading = current.get_or_insert_with(|| Reading::new("V1"));
        match first {
            '.' => {
                // A chord line goes over the next lyric line; one with no
                // lyric line under it is a line of chords on its own.
                if let Some(previous) = chords.replace(raw[1..].to_owned()) {
                    lyric_line(reading, &previous, "");
                }
            }
            ' ' => {
                let above = chords.take();
                lyric_line(reading, above.as_deref().unwrap_or(""), &raw[1..]);
            }
            other => {
                // Not described by the format's documentation: the text is
                // kept as a lyric line.
                unknown_markers.insert(other.to_string());
                let above = chords.take();
                lyric_line(reading, above.as_deref().unwrap_or(""), raw);
            }
        }
    }
    if let Some(reading) = current.as_mut()
        && let Some(previous) = chords.take()
    {
        lyric_line(reading, &previous, "");
    }
    if let Some(reading) = current.take() {
        reading.finish(draft);
    }
    for value in unknown_sections {
        draft.warn(None, Notice::UnknownSectionType { value });
    }
    for marker in unknown_markers {
        draft.warn(None, Notice::UnknownLineMarker { marker });
    }
}

/// Adds a lyric line with `chords` above it. `||` in the lyrics starts a
/// new slide there.
fn lyric_line(reading: &mut Reading, chords: &str, lyrics: &str) {
    if !lyrics.contains("||") {
        let mut builder = LineBuilder::new();
        merge_chord_line(&mut builder, chords, lyrics);
        if !builder.is_empty() {
            reading.line(builder.finish());
        }
        return;
    }
    // Chords are placed by column, so they stay with the part they sit over.
    let mut column = 0;
    let chord_chars: Vec<char> = chords.chars().collect();
    let parts: Vec<&str> = lyrics.split("||").collect();
    for (i, part) in parts.iter().enumerate() {
        let width = part.chars().count();
        let over: String = chord_chars.iter().skip(column).take(width).collect();
        let mut builder = LineBuilder::new();
        merge_chord_line(&mut builder, &over, part.trim_start());
        if !builder.is_empty() && !part.trim().is_empty() {
            reading.line(builder.finish());
        }
        column += width + 2;
        if i + 1 < parts.len() {
            reading.new_slide();
        }
    }
}

/// Uses the presentation order as the verse order. Names are matched
/// without regard to case; the draft warns about names the song lacks.
fn apply_order(order: &str, draft: &mut Draft) {
    let names = split_order(order)
        .into_iter()
        .map(|name| {
            draft
                .sections
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(&name))
                .map_or(name, |s| s.name.clone())
        })
        .collect();
    draft.order = Some(names);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ids;
    use opal_model::{Body, Line};

    const SONG: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<song>
  <title>Morning Has Broken</title>
  <author>Eleanor Farjeon</author>
  <copyright>Public domain</copyright>
  <presentation>V1 C v2 C</presentation>
  <hymn_number>42</hymn_number>
  <capo print="false">2</capo>
  <tempo>72</tempo>
  <ccli></ccli>
  <theme>Morning; Creation</theme>
  <alttheme></alttheme>
  <user1></user1>
  <key>C</key>
  <aka>Morning Has Broken (hymn)</aka>
  <key_line></key_line>
  <lyrics>[V1]
.C       Dm  G
 Morning has broken
 Like the first morning||
 Blackbird has spoken

[C]
 Praise for the singing
;a note for the band
 Praise for the morning

[V2]
 Sweet the rain's new fall
</lyrics>
  <style index="default_style"></style>
</song>
"#;

    fn import_song(text: &str) -> ImportOutput {
        let mut importer = Importer::new(Ids::sequential());
        import(&mut importer, text.as_bytes(), "Morning Has Broken")
    }

    fn plain(line: &Line) -> String {
        line.plain_text()
    }

    #[test]
    fn detects_songs() {
        assert!(detect(&SONG.to_ascii_lowercase()));
        assert!(!detect(
            "<song xmlns=\"http://openlyrics.info/namespace/2009/song\"><lyrics>"
        ));
        assert!(!detect("<song><lyrics></lyrics></song>"));
    }

    #[test]
    fn reads_fields_sections_chords_and_order() {
        let out = import_song(SONG);
        assert_eq!(out.skipped, []);
        let item = &out.items[0].item;
        assert_eq!(item.title, "Morning Has Broken");
        let Body::Song { core, content } = &item.body else {
            panic!("a song");
        };
        assert_eq!(core.authors[0].name, "Eleanor Farjeon");
        assert_eq!(core.copyright.as_deref(), Some("Public domain"));
        assert_eq!(
            core.key.as_ref().map(ToString::to_string).as_deref(),
            Some("C")
        );
        assert_eq!(core.topics, ["Morning", "Creation"]);
        assert_eq!(core.alternate_titles, ["Morning Has Broken (hymn)"]);

        let sections: Vec<(String, usize)> = content
            .sections
            .iter()
            .map(|s| (s.id.to_string(), s.slides.len()))
            .collect();
        assert_eq!(sections.len(), 3);
        // `||` split the first verse into two slides.
        assert_eq!(sections[0].1, 2);
        let first = &content.sections[0].slides[0];
        assert_eq!(plain(&first[0]), "Morning has broken");
        let Line::Text(text) = &first[0] else {
            panic!("chords make a ChordPro-style line");
        };
        assert_eq!(text, "[C]Morning [Dm]has [G]broken");
        // The undocumented `;` line was kept, and said so.
        assert_eq!(content.sections[1].slides[0].len(), 3);
        assert!(
            out.warnings
                .iter()
                .any(|w| w.message.fluent_id() == "import-warning-unknown-line-marker")
        );
        // The order names sections in any case.
        let order: Vec<String> = content.variations[0]
            .order
            .iter()
            .flatten()
            .map(ToString::to_string)
            .collect();
        assert_eq!(order.len(), 4);
        assert_eq!(order[1], order[3]);
        // Fields with no home are kept.
        assert!(item.metadata.contains_key(crate::meta::OTHER));
    }

    #[test]
    fn numbered_verses_and_unknown_sections() {
        let out = import_song(
            "<song><title>T</title><presentation></presentation>\
             <lyrics>[1]\n one\n[2]\n two\n[Outro bit]\n three\n</lyrics></song>",
        );
        let Body::Song { content, .. } = &out.items[0].item.body else {
            panic!("a song");
        };
        assert_eq!(content.sections.len(), 3);
        assert_eq!(content.sections[0].section_type, SectionType::Verse);
        assert_eq!(content.sections[1].label.as_deref(), Some("Verse 2"));
        assert_eq!(content.sections[2].label.as_deref(), Some("Outro bit"));
    }

    #[test]
    fn bad_xml_is_skipped() {
        let out = import_song("<song><title>broken</song>");
        assert_eq!(out.items.len(), 0);
        assert_eq!(out.skipped.len(), 1);
    }
}
