//! Writing songs and custom slides as OpenLyrics 0.9 XML
//! (<https://docs.openlyrics.org>), so other programs can read them.
//!
//! What goes where:
//!
//! - The title (marked `original`, with the words' language when known),
//!   other titles, authors and their roles (words and music as two
//!   authors), copyright, CCLI number, key, tempo, songbooks, topics (as
//!   themes) and the notes (as comments, one a paragraph).
//! - Fields the importers kept in `opal.import` metadata go back where
//!   they came from: released, time signature, publisher, keywords,
//!   arrangers and a tempo written as words.
//! - The default variation's order is the verse order. Other variations,
//!   their replacement words and keys have no place in OpenLyrics.
//! - Each section is a `<verse>` named by its type (`v1`, `c`, `b1`, `o1`…;
//!   tags and other sections are `o`). An instrumental section with only
//!   chords is an `<instrument>`. Section labels are not kept.
//! - Each slide is a `<lines>`; an optional break splits a slide into
//!   `<lines break="optional">` and the `<lines>` after it.
//! - Chords are `<chord root="…" structure="…" bass="…"/>` where the
//!   suffix is one OpenLyrics names, and `<chord name="…"/>` (the 0.8
//!   form, which readers still understand) otherwise.
//! - Formatting is `<tag name="…">` around the text, defined in `<format>`
//!   as HTML: bold, italic, underline, strikethrough, raised and lowered
//!   text, colour, highlight, capitals, size and font. Styles are written
//!   as the formatting they give; turning a mark off is not kept.
//! - Translations are verses with their language.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use opal_model::style::{StyleLookup, StyleSources, resolve_marks};
use opal_model::text::{Caps, Marks, RunBody};
use opal_model::{AuthorRole, Body, Item, Line, LyricContent, Section, SectionType, Slide};
use serde_json::Value;

use crate::meta;
use crate::openlyrics::STRUCTURES;

/// The OpenLyrics namespace.
const NAMESPACE: &str = "http://openlyrics.info/namespace/2009/song";

/// `item` as an OpenLyrics document, written by `application` (such as
/// `Opal Presenter 1.0`). Runs that use styles are written with the
/// formatting `library` (or else the item's own copies) gives them. `None`
/// for items other than songs and custom slides.
#[must_use]
pub fn export(item: &Item, library: &dyn StyleLookup, application: &str) -> Option<String> {
    let lyrics = item.body.lyrics()?;
    let mut writer = Writer {
        item,
        library,
        tags: BTreeMap::new(),
    };
    let names = verse_names(&lyrics.sections);
    let lyrics_xml = writer.lyrics(lyrics, &names);
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = write!(
        xml,
        "<song xmlns=\"{NAMESPACE}\" version=\"0.9\" createdIn=\"{app}\" modifiedIn=\"{app}\"",
        app = attr(application)
    );
    if let Some(modified) = item.modified.as_ref().filter(|m| m.is_valid()) {
        let _ = write!(xml, " modifiedDate=\"{}\"", attr(modified.as_str()));
    }
    xml.push_str(">\n");
    writer.properties(&mut xml, lyrics, &names);
    writer.format(&mut xml);
    xml.push_str(&lyrics_xml);
    xml.push_str("</song>\n");
    Some(xml)
}

/// A file name for `item`'s OpenLyrics file: its title and authors, as
/// other programs name them (`Amazing Grace (John Newton).xml`), without
/// characters file systems refuse.
#[must_use]
pub fn file_name(item: &Item) -> String {
    let authors: Vec<&str> = item
        .body
        .song_core()
        .map_or_default(|core| core.authors.iter().map(|a| a.name.as_str()).collect());
    let name = if authors.is_empty() {
        item.title.clone()
    } else {
        format!("{} ({})", item.title, authors.join(", "))
    };
    let mut clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    clean = clean.trim_matches(['.', ' ']).to_owned();
    if clean.chars().count() > 120 {
        let short: String = clean.chars().take(120).collect();
        short.trim_end().clone_into(&mut clean);
    }
    if clean.is_empty() {
        "Song".clone_into(&mut clean);
    }
    format!("{clean}.xml")
}

/// A formatting tag: its name and opening and closing HTML.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Tag {
    name: String,
    open: String,
    close: String,
}

struct Writer<'a> {
    item: &'a Item,
    library: &'a dyn StyleLookup,
    /// The tags the words use, by name.
    tags: BTreeMap<String, Tag>,
}

impl Writer<'_> {
    #[allow(
        clippy::too_many_lines,
        reason = "one block for each property, in the order OpenLyrics lists them"
    )]
    fn properties(
        &self,
        xml: &mut String,
        lyrics: &LyricContent,
        names: &BTreeMap<String, String>,
    ) {
        let item = self.item;
        let core = item.body.song_core();
        xml.push_str("  <properties>\n    <titles>\n");
        let language = lyrics
            .language
            .as_ref()
            .map_or_default(|l| format!(" lang=\"{}\"", attr(l.as_str())));
        let _ = writeln!(
            xml,
            "      <title{language} original=\"true\">{}</title>",
            text(&item.title)
        );
        for title in core.map(|c| &c.alternate_titles).into_iter().flatten() {
            if !title.trim().is_empty() && *title != item.title {
                let _ = writeln!(xml, "      <title>{}</title>", text(title));
            }
        }
        xml.push_str("    </titles>\n");

        let mut authors = Vec::new();
        for author in core.map(|c| &c.authors).into_iter().flatten() {
            let name = author.name.trim();
            if name.is_empty() {
                continue;
            }
            let types: &[&str] = match &author.role {
                Some(AuthorRole::Words) => &["words"],
                Some(AuthorRole::Music) => &["music"],
                Some(AuthorRole::WordsAndMusic) => &["words", "music"],
                Some(AuthorRole::Translation) => &["translation"],
                _ => &[""],
            };
            for kind in types {
                authors.push((*kind, name.to_owned()));
            }
        }
        for arranger in strings(item, meta::ARRANGERS) {
            authors.push(("arrangement", arranger));
        }
        if !authors.is_empty() {
            xml.push_str("    <authors>\n");
            for (kind, name) in authors {
                let kind = if kind.is_empty() {
                    String::new()
                } else {
                    format!(" type=\"{kind}\"")
                };
                let _ = writeln!(xml, "      <author{kind}>{}</author>", text(&name));
            }
            xml.push_str("    </authors>\n");
        }

        let mut simple = |name: &str, value: Option<String>| {
            if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
                let _ = writeln!(xml, "    <{name}>{}</{name}>", text(value.trim()));
            }
        };
        simple("copyright", core.and_then(|c| c.copyright.clone()));
        simple(
            "ccliNo",
            core.and_then(|c| c.ccli.clone())
                .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
        );
        simple("released", string(item, meta::RELEASED));
        simple("key", core.and_then(|c| c.key.clone()));
        simple("timeSignature", string(item, meta::TIME));
        simple("publisher", string(item, meta::PUBLISHER));
        simple("keywords", string(item, meta::KEYWORDS));
        let tempo = core.and_then(|c| c.tempo);
        if let Some(bpm) = tempo.filter(|t| t.fract() == 0.0 && (30.0..=250.0).contains(t)) {
            let _ = writeln!(xml, "    <tempo type=\"bpm\">{bpm}</tempo>");
        } else if let Some(words) = tempo
            .map(|t| t.to_string())
            .or_else(|| string(item, meta::TEMPO))
        {
            let _ = writeln!(xml, "    <tempo type=\"text\">{}</tempo>", text(&words));
        }

        let order: Vec<&str> = lyrics
            .default_variation()
            .and_then(|v| v.order.as_ref())
            .into_iter()
            .flatten()
            .filter_map(|id| names.get(id.as_str()).map(String::as_str))
            .collect();
        if !order.is_empty() {
            let _ = writeln!(xml, "    <verseOrder>{}</verseOrder>", order.join(" "));
        }

        let books: Vec<_> = core
            .map(|c| &c.songbooks)
            .into_iter()
            .flatten()
            .filter(|b| !b.name.trim().is_empty())
            .collect();
        if !books.is_empty() {
            xml.push_str("    <songbooks>\n");
            for book in books {
                let entry = book
                    .entry
                    .as_deref()
                    .map(str::trim)
                    .filter(|e| !e.is_empty())
                    .map_or_default(|e| format!(" entry=\"{}\"", attr(e)));
                let _ = writeln!(
                    xml,
                    "      <songbook name=\"{}\"{entry}/>",
                    attr(book.name.trim())
                );
            }
            xml.push_str("    </songbooks>\n");
        }
        let topics: Vec<_> = core
            .map(|c| &c.topics)
            .into_iter()
            .flatten()
            .filter(|t| !t.trim().is_empty())
            .collect();
        if !topics.is_empty() {
            xml.push_str("    <themes>\n");
            for topic in topics {
                let _ = writeln!(xml, "      <theme>{}</theme>", text(topic.trim()));
            }
            xml.push_str("    </themes>\n");
        }
        let comments: Vec<&str> = item
            .notes
            .as_deref()
            .unwrap_or("")
            .split("\n\n")
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .collect();
        if !comments.is_empty() {
            xml.push_str("    <comments>\n");
            for comment in comments {
                let _ = writeln!(xml, "      <comment>{}</comment>", text(comment));
            }
            xml.push_str("    </comments>\n");
        }
        xml.push_str("  </properties>\n");
    }

    fn format(&self, xml: &mut String) {
        if self.tags.is_empty() {
            return;
        }
        xml.push_str("  <format>\n    <tags application=\"Opal Presenter\">\n");
        for tag in self.tags.values() {
            let _ = writeln!(
                xml,
                "      <tag name=\"{}\">\n        <open>{}</open>\n        <close>{}</close>\n      </tag>",
                attr(&tag.name),
                text(&tag.open),
                text(&tag.close)
            );
        }
        xml.push_str("    </tags>\n  </format>\n");
    }

    fn lyrics(&mut self, lyrics: &LyricContent, names: &BTreeMap<String, String>) -> String {
        let mut xml = String::from("  <lyrics>\n");
        let original = lyrics.language.as_ref().map(|l| l.as_str().to_owned());
        for section in &lyrics.sections {
            let name = &names[section.id.as_str()];
            if is_instrument(section) {
                let _ = writeln!(xml, "    <instrument name=\"{name}\">");
                for slide in &section.slides {
                    xml.push_str("      <lines>");
                    for line in slide {
                        for run in line.to_runs() {
                            if let RunBody::Chord(chord) = &run.body {
                                let _ = write!(xml, "<beat>{}</beat>", chord_xml(chord));
                            }
                        }
                    }
                    xml.push_str("</lines>\n");
                }
                xml.push_str("    </instrument>\n");
                continue;
            }
            self.verse(&mut xml, name, original.as_deref(), &section.slides);
        }
        for (language, sections) in &lyrics.translations {
            for section in &lyrics.sections {
                if let Some(translated) = sections.get(&section.id) {
                    let name = &names[section.id.as_str()];
                    self.verse(&mut xml, name, Some(language.as_str()), &translated.slides);
                }
            }
        }
        xml.push_str("  </lyrics>\n");
        xml
    }

    fn verse(&mut self, xml: &mut String, name: &str, language: Option<&str>, slides: &[Slide]) {
        let lang = language.map_or_default(|l| format!(" lang=\"{}\"", attr(l)));
        let _ = writeln!(xml, "    <verse name=\"{name}\"{lang}>");
        for slide in slides {
            // An optional break splits the slide into parts.
            let parts: Vec<&[Line]> = slide.split(Line::is_optional_break).collect();
            let last = parts.len().saturating_sub(1);
            for (index, part) in parts.iter().enumerate() {
                let lines: Vec<String> = part
                    .iter()
                    .filter(|line| !line.is_break())
                    .map(|line| self.line(line))
                    .collect();
                let attribute = if index < last {
                    " break=\"optional\""
                } else {
                    ""
                };
                let _ = writeln!(
                    xml,
                    "      <lines{attribute}>{}</lines>",
                    lines.join("<br/>")
                );
            }
        }
        xml.push_str("    </verse>\n");
    }

    /// One line's words, chords and formatting.
    fn line(&mut self, line: &Line) -> String {
        let overrides = BTreeMap::new();
        let sources = StyleSources {
            theme_overrides: &overrides,
            library: self.library,
            fallbacks: &self.item.style_fallbacks,
            palette: None,
        };
        let mut xml = String::new();
        for run in line.to_runs() {
            match &run.body {
                RunBody::Chord(chord) => xml.push_str(&chord_xml(chord)),
                // A field's value depends on the service: OpenLyrics has
                // no place for it.
                RunBody::Field(_) => {}
                RunBody::Text(words) => {
                    let marks = resolve_marks(&run, &sources).marks;
                    let tags = tags_for(&marks);
                    for tag in &tags {
                        let _ = write!(xml, "<tag name=\"{}\">", attr(&tag.name));
                    }
                    xml.push_str(&text(words));
                    for _ in &tags {
                        xml.push_str("</tag>");
                    }
                    for tag in tags {
                        self.tags.insert(tag.name.clone(), tag);
                    }
                }
            }
        }
        xml
    }
}

/// Whether a section is written as an `<instrument>`: an instrumental
/// section with chords and no words, one line to a slide.
fn is_instrument(section: &Section) -> bool {
    section.section_type == SectionType::Instrumental
        && section.slides.iter().all(|slide| slide.len() <= 1)
        && section
            .slides
            .iter()
            .flatten()
            .any(|line| !line.chords().is_empty())
        && section
            .slides
            .iter()
            .flatten()
            .all(|line| line.plain_text().trim().is_empty())
}

/// Each section's OpenLyrics name, by section id: its id where that is a
/// name OpenLyrics allows for its type, otherwise its type's letter and a
/// number.
fn verse_names(sections: &[Section]) -> BTreeMap<String, String> {
    let mut taken = BTreeSet::new();
    let mut names = BTreeMap::new();
    for section in sections {
        let instrument = is_instrument(section);
        let letter = if instrument {
            's'
        } else {
            match section.section_type {
                SectionType::Verse => 'v',
                SectionType::Chorus => 'c',
                SectionType::PreChorus => 'p',
                SectionType::Bridge => 'b',
                SectionType::Intro => 'i',
                SectionType::Ending => 'e',
                _ => 'o',
            }
        };
        let id = section.id.as_str();
        let fits = id.starts_with(letter) && valid_name(id, instrument);
        let number: String = id
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(char::is_ascii_digit)
            .collect();
        let mut candidates = Vec::new();
        if fits {
            candidates.push(id.to_owned());
        }
        if !number.is_empty() && number.len() <= 2 && !number.starts_with('0') {
            candidates.push(format!("{letter}{number}"));
        }
        if letter != 'v' {
            candidates.push(letter.to_string());
        }
        let name = candidates
            .into_iter()
            .find(|name| !taken.contains(name))
            .or_else(|| {
                (1..100)
                    .map(|n| format!("{letter}{n}"))
                    .find(|name| !taken.contains(name))
            })
            .or_else(|| {
                ('a'..='z')
                    .map(|suffix| format!("{letter}99{suffix}"))
                    .find(|name| !taken.contains(name))
            })
            .unwrap_or_else(|| format!("{letter}1"));
        taken.insert(name.clone());
        names.insert(id.to_owned(), name);
    }
    names
}

/// Whether `name` is an allowed verse (or instrument) name: a type
/// letter, an optional number (required for verses) and an optional
/// letter.
fn valid_name(name: &str, instrument: bool) -> bool {
    let mut chars = name.chars();
    let Some(letter) = chars.next() else {
        return false;
    };
    let rest: String = chars.collect();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let after = &rest[digits.len()..];
    let suffix_ok =
        after.is_empty() || (after.len() == 1 && after.chars().all(|c| c.is_ascii_lowercase()));
    let digits_ok = digits.is_empty() || !digits.starts_with('0');
    match letter {
        'v' if !instrument => !digits.is_empty() && digits_ok && suffix_ok,
        'c' | 'p' | 'b' | 'o' | 'i' | 'e' if !instrument => {
            digits.len() <= 2 && digits_ok && suffix_ok
        }
        'i' | 'e' | 's' | 'm' if instrument => digits.len() <= 2 && digits_ok && suffix_ok,
        _ => false,
    }
}

/// A chord as an OpenLyrics `<chord>`: its root, structure and bass where
/// the suffix is one OpenLyrics names, otherwise by name.
fn chord_xml(chord: &str) -> String {
    let chord = chord.trim();
    if let Some((root, rest)) = split_note(chord) {
        let (suffix, bass) = match rest.rsplit_once('/') {
            Some((suffix, bass)) => match split_note(bass) {
                Some((bass, "")) => (suffix, Some(bass)),
                _ => (rest, None),
            },
            None => (rest, None),
        };
        let structure = STRUCTURES
            .iter()
            .find(|(_, known)| *known == suffix)
            .map(|(name, _)| *name);
        if let Some(structure) = structure {
            let mut xml = format!("<chord root=\"{root}\"");
            if !structure.is_empty() {
                let _ = write!(xml, " structure=\"{structure}\"");
            }
            if let Some(bass) = bass {
                let _ = write!(xml, " bass=\"{bass}\"");
            }
            xml.push_str("/>");
            return xml;
        }
    }
    format!("<chord name=\"{}\"/>", attr(chord))
}

/// A note name at the start of `text` (`C`, `F#`, `Bb`) and what follows.
fn split_note(text: &str) -> Option<(&str, &str)> {
    let first = text.chars().next()?;
    if !('A'..='G').contains(&first) {
        return None;
    }
    let length = if text[1..].starts_with(['#', 'b']) {
        2
    } else {
        1
    };
    Some(text.split_at(length))
}

/// The formatting tags for a run's marks, outermost first.
fn tags_for(marks: &Marks) -> Vec<Tag> {
    let simple = |name: &str, element: &str| Tag {
        name: name.to_owned(),
        open: format!("<{element}>"),
        close: format!("</{element}>"),
    };
    let span = |name: String, style: String| Tag {
        name,
        open: format!("<span style=\"{style}\">"),
        close: "</span>".to_owned(),
    };
    let mut tags = Vec::new();
    // OpenLP's own names where it has them, so it shows them too.
    if marks.b == Some(true) {
        tags.push(simple("st", "strong"));
    }
    if marks.i == Some(true) {
        tags.push(simple("it", "em"));
    }
    if marks.u == Some(true) {
        tags.push(simple("u", "u"));
    }
    if marks.s == Some(true) {
        tags.push(simple("strike", "s"));
    }
    if marks.sup == Some(true) {
        tags.push(simple("su", "sup"));
    }
    if marks.sub == Some(true) {
        tags.push(simple("sb", "sub"));
    }
    if let Some(colour) = marks
        .color
        .as_deref()
        .filter(|c| opal_model::text::is_colour(c))
    {
        let hex = colour.trim_start_matches('#').to_ascii_uppercase();
        tags.push(span(format!("colour-{hex}"), format!("color:#{hex}")));
    }
    if let Some(colour) = marks
        .highlight
        .as_deref()
        .filter(|c| opal_model::text::is_colour(c))
    {
        let hex = colour.trim_start_matches('#').to_ascii_uppercase();
        tags.push(span(
            format!("highlight-{hex}"),
            format!("background-color:#{hex}"),
        ));
    }
    match marks.caps {
        Some(Caps::All) => tags.push(span("caps".into(), "text-transform:uppercase".into())),
        Some(Caps::Small) => tags.push(span("small-caps".into(), "font-variant:small-caps".into())),
        _ => {}
    }
    if let Some(size) = marks.size.filter(|s| s.is_finite() && *s > 0.0) {
        let percent = (size * 100.0).round();
        tags.push(span(
            format!("size-{percent}"),
            format!("font-size:{percent}%"),
        ));
    }
    if let Some(font) = marks.font.as_deref() {
        let font: String = font
            .chars()
            .filter(|c| !matches!(c, '"' | '\'' | ';' | ',' | '<' | '>'))
            .collect();
        let font = font.trim();
        if !font.is_empty() {
            let slug = opal_model::slug::slug(font);
            tags.push(span(format!("font-{slug}"), format!("font-family:{font}")));
        }
    }
    tags
}

/// A metadata value written by an importer, as text.
fn string(item: &Item, key: &str) -> Option<String> {
    match item.metadata.get(key)? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// A metadata list written by an importer.
fn strings(item: &Item, key: &str) -> Vec<String> {
    match item.metadata.get(key) {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::String(text)) => vec![text.clone()],
        _ => Vec::new(),
    }
}

/// Text for element content: `&`, `<` and `>` escaped, and characters XML
/// does not allow left out.
fn text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Text for an attribute value: as [`text`], with quotes and line breaks
/// escaped too.
fn attr(value: &str) -> String {
    text(value)
        .replace('"', "&quot;")
        .replace('\n', "&#10;")
        .replace('\r', "&#13;")
        .replace('\t', "&#9;")
}

/// Whether `body` is something [`export`] writes.
#[must_use]
pub const fn can_export(body: &Body) -> bool {
    matches!(body, Body::Song { .. } | Body::Slides { .. })
}
