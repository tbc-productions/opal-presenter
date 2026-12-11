//! ChordPro (<https://www.chordpro.org>) and the common dialects around it.
//!
//! - Meta-data directives (`{title}`, `{artist}`, `{key}`, `{meta: name
//!   value}` and so on) map to core fields or `opal.import` metadata.
//! - `{start_of_verse}`, `{start_of_chorus}`, `{start_of_bridge}` and custom
//!   `{start_of_…}` environments (with a label as the argument or
//!   `label="…"`) are sections; a blank line inside one starts a new slide.
//!   Lyrics outside any environment are verses, split at blank lines.
//! - `{chorus}` repeats the last chorus, which gives the song a default
//!   variation with that order.
//! - `{new_page}` and `{column_break}` start a new slide; `{new_song}` a new
//!   song in the same file.
//! - Markup (`<b>`, `<i>`, `<span foreground="…">`) becomes runs, and
//!   `[*text]` annotations are kept like chords.
//! - Tolerated dialects: directives in any case and with selectors
//!   (`{title-guitar}`), `{c: Chorus}` comments and `Verse 1:` or
//!   `[Chorus]` lines used as section headings, chords on the line above
//!   the lyrics, `{ccli}`, and files that are not UTF-8.
//! - Tablature, grids and notation blocks are left out with a warning.
//!   Font, size, colour and output directives are ignored.

use std::collections::BTreeSet;
use std::path::Path;

use opal_model::text::Marks;
use opal_model::{AuthorRole, SectionType, Slide};

use crate::decode::{decode, lines};
use crate::draft::{Draft, DraftKind, DraftSection, section_word, type_letter};
use crate::inline::{LineBuilder, colour, is_chord_line, merge_chord_line};
use crate::notice::Notice;
use crate::{Format, ImportOutput, Importer, TextFormat, meta};

const FORMAT: Format = Format::File(TextFormat::ChordPro);

const EXTENSIONS: [&str; 7] = ["cho", "crd", "chopro", "chord", "pro", "chordpro", "chopro"];

pub(crate) fn detect(extension: &str, lower: &str) -> bool {
    EXTENSIONS.contains(&extension)
        || ["{title", "{t:", "{start_of_", "{soc}", "{sov}", "{new_song"]
            .iter()
            .any(|marker| lower.contains(marker))
}

/// Imports a ChordPro file, which may hold several songs.
pub fn import(importer: &mut Importer, bytes: &[u8], source: &str) -> ImportOutput {
    let mut out = ImportOutput::default();
    let decoded = decode(bytes);
    let mut songs: Vec<Vec<&str>> = vec![Vec::new()];
    for line in lines(&decoded.text) {
        let directive = parse_directive(line.trim());
        if directive.is_some_and(|d| matches!(d.name.as_str(), "new_song" | "ns")) {
            songs.push(Vec::new());
        } else if let Some(song) = songs.last_mut() {
            song.push(line);
        }
    }
    songs.retain(|song| song.iter().any(|line| !line.trim().is_empty()));
    let stem = Path::new(source)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_owned();
    for (index, song) in songs.iter().enumerate() {
        let mut parser = Parser::new();
        if index == 0
            && let Some(encoding) = decoded.guessed
        {
            parser.draft.warn(
                None,
                Notice::EncodingGuessed {
                    encoding: encoding.to_owned(),
                },
            );
        }
        for line in song {
            parser.line(line);
        }
        let mut draft = parser.finish();
        if draft.title.is_empty() && songs.len() == 1 {
            draft.add_title(&stem);
        }
        let source_id = (songs.len() > 1).then(|| (index + 1).to_string());
        draft.finish(importer, FORMAT, source, source_id.as_deref(), &mut out);
    }
    out
}

struct Directive {
    /// Lowercase, without a selector.
    name: String,
    /// The argument, with `label="…"` unwrapped.
    value: String,
}

fn parse_directive(line: &str) -> Option<Directive> {
    let inner = line.strip_prefix('{')?;
    let inner = inner.strip_suffix('}').unwrap_or(inner).trim();
    let split = inner
        .find(|c: char| c == ':' || c.is_whitespace())
        .unwrap_or(inner.len());
    let (name, rest) = inner.split_at(split);
    let mut name = name.trim().to_ascii_lowercase();
    if name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'!'))
    {
        return None;
    }
    // A selector (`{title-guitar}`, `{comment-alto!}`) is dropped.
    if let Some(dash) = name.find('-') {
        name.truncate(dash);
    }
    let rest = rest.trim_start();
    let value = rest.strip_prefix(':').unwrap_or(rest).trim();
    Some(Directive {
        name,
        value: attribute(value, "label").unwrap_or_else(|| value.to_owned()),
    })
}

/// The value of `name="…"` (or `'…'`) in a directive's argument.
fn attribute(text: &str, name: &str) -> Option<String> {
    let at = text.find(&format!("{name}="))?;
    if at > 0 && !text[..at].ends_with(' ') {
        return None;
    }
    let rest = &text[at + name.len() + 1..];
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let rest = &rest[1..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_owned())
}

/// A heading line in dialects without environments: `Verse 1:`,
/// `[Chorus]`, `CHORUS 2`. Single letters are not headings (`[C]` is a
/// chord).
fn heading(line: &str) -> Option<(SectionType, Option<String>, String)> {
    let text = line.trim();
    let text = text
        .strip_prefix('[')
        .and_then(|t| t.strip_suffix(']'))
        .or_else(|| text.strip_prefix('(').and_then(|t| t.strip_suffix(')')))
        .unwrap_or(text);
    let text = text.trim().trim_end_matches(':').trim();
    let split = text
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(text.len());
    let (word, number) = text.split_at(split);
    let word = word.trim();
    let number = number.trim();
    if word.chars().count() < 3
        || number.len() > 3
        || !number.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    let section_type = section_word(word)?;
    Some((
        section_type,
        (!number.is_empty()).then(|| number.to_owned()),
        text.to_owned(),
    ))
}

struct Current {
    name: String,
    section_type: SectionType,
    number: Option<String>,
    label: Option<String>,
    slides: Vec<Slide>,
    slide: Slide,
    /// Opened by a `{start_of_…}` directive rather than implied.
    environment: bool,
}

struct Parser {
    draft: Draft,
    current: Option<Current>,
    counts: Vec<(SectionType, u32)>,
    order: Vec<String>,
    recalled: bool,
    last_chorus: Option<String>,
    pending_chords: Option<String>,
    skipping: Option<String>,
    unknown: BTreeSet<String>,
}

impl Parser {
    fn new() -> Self {
        Self {
            draft: Draft::new(DraftKind::Song),
            current: None,
            counts: Vec::new(),
            order: Vec::new(),
            recalled: false,
            last_chorus: None,
            pending_chords: None,
            skipping: None,
            unknown: BTreeSet::new(),
        }
    }

    fn line(&mut self, line: &str) {
        let trimmed = line.trim();
        if self.skipping.is_some() {
            if parse_directive(trimmed)
                .is_some_and(|d| d.name.starts_with("end_of_") || short_end(&d.name).is_some())
            {
                self.skipping = None;
            }
            return;
        }
        if trimmed.starts_with('#') {
            return;
        }
        if let Some(directive) = parse_directive(trimmed) {
            self.flush_chords();
            self.directive(directive);
            return;
        }
        if trimmed.is_empty() {
            self.flush_chords();
            let in_environment = self.current.as_ref().is_some_and(|c| c.environment);
            if in_environment {
                self.end_slide();
            } else {
                self.end_section();
            }
            return;
        }
        if !self.current.as_ref().is_some_and(|c| c.environment)
            && let Some((section_type, number, label)) = heading(trimmed)
        {
            self.flush_chords();
            self.start_section(section_type, number, Some(label), false);
            return;
        }
        if !line.contains('[') && is_chord_line(line) {
            self.flush_chords();
            self.pending_chords = Some(line.trim_end().to_owned());
            return;
        }
        let mut builder = LineBuilder::new();
        match self.pending_chords.take() {
            Some(chords) => merge_chord_line(&mut builder, &chords, line),
            None => lyric_line(&mut builder, line),
        }
        self.push_line(builder.finish());
    }

    fn flush_chords(&mut self) {
        if let Some(chords) = self.pending_chords.take() {
            let mut builder = LineBuilder::new();
            merge_chord_line(&mut builder, &chords, "");
            self.push_line(builder.finish());
        }
    }

    fn push_line(&mut self, line: opal_model::Line) {
        if self.current.is_none() {
            self.start_section(SectionType::Verse, None, None, false);
        }
        if let Some(current) = &mut self.current {
            current.slide.push(line);
        }
    }

    fn end_slide(&mut self) {
        if let Some(current) = &mut self.current
            && !current.slide.is_empty()
        {
            current.slides.push(std::mem::take(&mut current.slide));
        }
    }

    fn end_section(&mut self) {
        self.end_slide();
        if let Some(current) = self.current.take() {
            if current.slides.is_empty() {
                // A heading with nothing under it yet keeps waiting for
                // lyrics after a blank line.
                if current.label.is_some() && !current.environment {
                    self.current = Some(current);
                }
                return;
            }
            if current.section_type == SectionType::Chorus {
                self.last_chorus = Some(current.name.clone());
            }
            self.order.push(current.name.clone());
            self.draft.add_section(DraftSection {
                name: current.name,
                section_type: current.section_type,
                number: current.number,
                label: current.label,
                slides: current.slides,
            });
        }
    }

    fn start_section(
        &mut self,
        section_type: SectionType,
        number: Option<String>,
        label: Option<String>,
        environment: bool,
    ) {
        // A heading directly above an environment labels it.
        let mut label = label;
        if environment
            && let Some(current) = &self.current
            && current.slides.is_empty()
            && current.slide.is_empty()
            && label.is_none()
        {
            label.clone_from(&current.label);
        }
        if self
            .current
            .as_ref()
            .is_some_and(|c| c.slides.is_empty() && c.slide.is_empty())
        {
            self.current = None;
        } else {
            self.end_section();
        }
        let count = if let Some((_, n)) = self.counts.iter_mut().find(|(t, _)| *t == section_type) {
            *n += 1;
            *n
        } else {
            self.counts.push((section_type.clone(), 1));
            1
        };
        let name = format!("{}{count}", type_letter(&section_type));
        self.current = Some(Current {
            name,
            number: number.or_else(|| Some(count.to_string())),
            section_type,
            label,
            slides: Vec::new(),
            slide: Slide::new(),
            environment,
        });
    }

    #[allow(clippy::too_many_lines)] // One arm per directive.
    #[allow(clippy::needless_pass_by_value)] // Built for the call, then read.
    fn directive(&mut self, d: Directive) {
        let value = d.value.as_str();
        match d.name.as_str() {
            "title" | "t" => self.draft.add_title(value),
            "subtitle" | "st" => {
                if !value.is_empty() && !self.draft.alternate_titles.iter().any(|t| t == value) {
                    self.draft.alternate_titles.push(value.to_owned());
                }
            }
            "meta" => {
                let (name, rest) = value.split_once(char::is_whitespace).unwrap_or((value, ""));
                let name = name.to_ascii_lowercase();
                if name != "meta" {
                    self.directive(Directive {
                        name,
                        value: rest.trim().to_owned(),
                    });
                }
            }
            "artist" => self.draft.push_meta(meta::ARTIST, value),
            "composer" => self.draft.add_author(value, Some(AuthorRole::Music)),
            "lyricist" => self.draft.add_author(value, Some(AuthorRole::Words)),
            "arranger" => self.draft.push_meta(meta::ARRANGERS, value),
            "copyright" => {
                self.draft.copyright = Some(match self.draft.copyright.take() {
                    Some(first) if !first.is_empty() => format!("{first}; {value}"),
                    _ => value.to_owned(),
                });
            }
            "album" => self.draft.set_meta(meta::ALBUM, value),
            "year" => self.draft.set_meta(meta::RELEASED, value),
            "key" => {
                if self.draft.key.is_none() {
                    self.draft.key = Some(value.to_owned());
                } else {
                    self.draft.set_other("key", value);
                }
            }
            "time" => self.draft.set_meta(meta::TIME, value),
            "tempo" => self.draft.tempo = Some(value.to_owned()),
            "capo" => self.draft.set_meta(meta::CAPO, value),
            "ccli" | "ccli_number" | "cclinumber" | "ccli_song" => {
                self.draft.ccli = Some(value.to_owned());
            }
            "tag" | "keywords" | "topic" | "theme" => {
                for topic in value.split([',', ';']) {
                    self.draft.add_topic(topic);
                }
            }
            "sorttitle" | "sortartist" | "duration" | "book" | "number" => {
                self.draft.set_other(&d.name, value);
            }
            "comment" | "c" | "comment_italic" | "ci" | "comment_box" | "cb" | "highlight" => {
                let in_environment = self.current.as_ref().is_some_and(|c| c.environment);
                match heading(value) {
                    Some((section_type, number, label)) if !in_environment => {
                        self.start_section(section_type, number, Some(label), false);
                    }
                    _ => self.draft.add_comment(value),
                }
            }
            "chorus" => {
                if let Some(chorus) = self.last_chorus.clone() {
                    self.end_section();
                    self.order.push(chorus);
                    self.recalled = true;
                } else {
                    self.end_section();
                    // The chorus may be the section just ended.
                    match self.last_chorus.clone() {
                        Some(chorus) => {
                            self.order.push(chorus);
                            self.recalled = true;
                        }
                        None => self.draft.warn(None, Notice::ChorusRecallWithoutChorus {}),
                    }
                }
            }
            "new_page" | "np" | "new_physical_page" | "npp" | "column_break" | "colb" => {
                self.end_slide();
            }
            name if name.starts_with("start_of_") || short_start(name).is_some() => {
                let kind = short_start(name)
                    .or_else(|| name.strip_prefix("start_of_"))
                    .unwrap_or(name);
                self.start_environment(kind, value);
            }
            name if name.starts_with("end_of_") || short_end(name).is_some() => self.end_section(),
            name if is_presentation_directive(name) => {}
            name if name.starts_with("x_") => {}
            name => {
                if self.unknown.insert(name.to_owned()) {
                    self.draft.warn(
                        None,
                        Notice::UnknownDirective {
                            directive: name.to_owned(),
                        },
                    );
                }
            }
        }
    }

    fn start_environment(&mut self, kind: &str, label: &str) {
        if matches!(kind, "tab" | "grid" | "abc" | "ly" | "svg" | "textblock") {
            self.end_section();
            self.draft.warn(
                None,
                Notice::SkippedBlock {
                    block: kind.to_owned(),
                },
            );
            self.skipping = Some(kind.to_owned());
            return;
        }
        let section_type = section_word(kind).unwrap_or(SectionType::Other);
        let label = (!label.is_empty()).then(|| label.to_owned()).or_else(|| {
            // A custom environment's name is its label.
            (section_type == SectionType::Other && kind != "other")
                .then(|| capitalise(&kind.replace('_', " ")))
        });
        self.start_section(section_type, None, label, true);
    }

    fn finish(mut self) -> Draft {
        self.flush_chords();
        self.end_section();
        let natural: Vec<&String> = self.draft.sections.iter().map(|s| &s.name).collect();
        if self.recalled && self.order.iter().collect::<Vec<_>>() != natural {
            self.draft.order = Some(self.order);
        }
        self.draft
    }
}

fn short_start(name: &str) -> Option<&'static str> {
    Some(match name {
        "soc" => "chorus",
        "sov" => "verse",
        "sob" => "bridge",
        "sot" => "tab",
        "sog" => "grid",
        _ => return None,
    })
}

fn short_end(name: &str) -> Option<&'static str> {
    Some(match name {
        "eoc" => "chorus",
        "eov" => "verse",
        "eob" => "bridge",
        "eot" => "tab",
        "eog" => "grid",
        _ => return None,
    })
}

/// Directives about printing: fonts, sizes, colours, pages, diagrams.
fn is_presentation_directive(name: &str) -> bool {
    const EXACT: [&str; 20] = [
        "define",
        "chord",
        "transpose",
        "image",
        "pagetype",
        "diagrams",
        "grid",
        "g",
        "no_grid",
        "ng",
        "titles",
        "columns",
        "col",
        "cf",
        "cs",
        "tf",
        "ts",
        "new_song",
        "ns",
        "chorus_label",
    ];
    const PREFIXES: [&str; 8] = [
        "chord", "chorus", "footer", "grid", "tab", "label", "toc", "text",
    ];
    EXACT.contains(&name)
        || PREFIXES.iter().any(|prefix| {
            name.strip_prefix(prefix)
                .is_some_and(|rest| matches!(rest, "font" | "size" | "colour" | "color"))
        })
        || name
            .strip_prefix("title")
            .is_some_and(|rest| matches!(rest, "font" | "size" | "colour" | "color"))
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Reads a lyric line: `[chords]`, `[*annotations]` and markup.
fn lyric_line(builder: &mut LineBuilder, line: &str) {
    let mut rest = line;
    let mut text = String::new();
    while let Some(c) = rest.chars().next() {
        if c == '['
            && let Some(close) = rest.find(']')
            && !rest[1..close].contains('[')
            && close > 1
        {
            builder.text(&decode_entities(&std::mem::take(&mut text)));
            let chord = &rest[1..close];
            builder.chord(chord.strip_prefix('*').unwrap_or(chord));
            rest = &rest[close + 1..];
            continue;
        }
        if c == '<'
            && let Some(close) = rest.find('>')
            && let Some(tag) = markup(&rest[1..close])
        {
            builder.text(&decode_entities(&std::mem::take(&mut text)));
            match tag {
                Markup::Open(marks) => builder.push(marks),
                Markup::Close => builder.pop(),
            }
            rest = &rest[close + 1..];
            continue;
        }
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    builder.text(&decode_entities(&text));
}

enum Markup {
    Open(Marks),
    Close,
}

/// ChordPro's Pango-style markup: the convenience tags and `<span>`.
fn markup(tag: &str) -> Option<Markup> {
    let tag = tag.trim();
    if let Some(name) = tag.strip_prefix('/') {
        return is_markup_name(name.trim()).then_some(Markup::Close);
    }
    let (name, attributes) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
    if !is_markup_name(name) {
        return None;
    }
    let mut marks = Marks::default();
    match name {
        "b" => marks.b = Some(true),
        "i" => marks.i = Some(true),
        "u" => marks.u = Some(true),
        "s" => marks.s = Some(true),
        "sup" => marks.sup = Some(true),
        "sub" => marks.sub = Some(true),
        "big" => marks.size = Some(1.2),
        "small" => marks.size = Some(0.83),
        "tt" => marks.font = Some("monospace".to_owned()),
        _ => {
            if let Some(c) = attribute(attributes, "foreground")
                .or_else(|| attribute(attributes, "color"))
                .and_then(|c| colour(&c))
            {
                marks.color = Some(c);
            }
            if let Some(c) = attribute(attributes, "background").and_then(|c| colour(&c)) {
                marks.highlight = Some(c);
            }
            if attribute(attributes, "weight").is_some_and(|w| w == "bold" || w == "heavy") {
                marks.b = Some(true);
            }
            if attribute(attributes, "style").is_some_and(|s| s == "italic" || s == "oblique") {
                marks.i = Some(true);
            }
            if attribute(attributes, "underline").is_some_and(|u| u != "none") {
                marks.u = Some(true);
            }
            if attribute(attributes, "strikethrough").is_some_and(|s| s == "true") {
                marks.s = Some(true);
            }
            if let Some(family) =
                attribute(attributes, "font_family").or_else(|| attribute(attributes, "face"))
            {
                marks.font = Some(family);
            }
            if let Some(size) = attribute(attributes, "size")
                .and_then(|s| s.strip_suffix('%').and_then(|p| p.parse::<f64>().ok()))
                .filter(|p| *p > 0.0)
            {
                marks.size = Some(size / 100.0);
            }
        }
    }
    Some(Markup::Open(marks))
}

fn is_markup_name(name: &str) -> bool {
    matches!(
        name,
        "b" | "i" | "u" | "s" | "sup" | "sub" | "big" | "small" | "tt" | "span"
    )
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directives() {
        let d = parse_directive("{Title: Amazing Grace}").unwrap();
        assert_eq!(
            (d.name.as_str(), d.value.as_str()),
            ("title", "Amazing Grace")
        );
        let d = parse_directive("{sov label=\"Verse 1\"}").unwrap();
        assert_eq!((d.name.as_str(), d.value.as_str()), ("sov", "Verse 1"));
        let d = parse_directive("{start_of_verse: Verse 2").unwrap();
        assert_eq!(d.value, "Verse 2");
        let d = parse_directive("{title-guitar: x}").unwrap();
        assert_eq!(d.name, "title");
        assert!(parse_directive("{ nope }").is_some());
        assert!(parse_directive("[G]la").is_none());
    }

    #[test]
    fn headings() {
        assert_eq!(heading("Verse 1:").map(|h| h.2), Some("Verse 1".to_owned()));
        assert_eq!(heading("[Chorus]").map(|h| h.0), Some(SectionType::Chorus));
        assert!(heading("[C]").is_none());
        assert!(heading("Chorus of angels sing").is_none());
    }

    #[test]
    fn markup_lines() {
        let mut b = LineBuilder::new();
        lyric_line(&mut b, "Sweet <b>[G]grace</b> &amp; [*Rit.]peace <3");
        let line = b.finish();
        let runs = line.to_runs();
        assert!(runs.iter().any(|r| r.marks.b == Some(true)));
        assert_eq!(line.chords(), ["G", "Rit."]);
        assert!(line.plain_text().ends_with("& peace <3"));
    }
}
