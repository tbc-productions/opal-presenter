//! OpenLyrics XML (<https://docs.openlyrics.org>), versions 0.8 and later.
//!
//! - Titles (the one marked `original` first), authors and their roles,
//!   copyright, CCLI number, key, tempo, songbooks, themes (as topics),
//!   comments and the verse order map to core fields and the default
//!   variation; the other properties go to `opal.import` metadata.
//! - Each `<lines>` is a slide. Lines are split by `<br/>` (0.9) or are
//!   `<line>` elements (0.8). A `<p style="page-break-after…"/>` (which
//!   OpenLP writes for a forced split) also starts a new slide.
//! - Chords in both styles: `<chord name="C"/>` before a syllable, and
//!   `<chord root="C" structure="min7" bass="E">text</chord>`. Roots in
//!   other notations (`chordNotation`) are read as English note names.
//! - `<tag name="…">` formatting becomes runs, using the file's
//!   `<format>` definitions where they are understood and OpenLP's default
//!   tag names otherwise.
//! - Verses in other languages than the original become translations.

use std::collections::{BTreeMap, BTreeSet};

use opal_model::text::Marks;
use opal_model::{AuthorRole, SectionType, Slide};
use roxmltree::Node;

use crate::decode::decode;
use crate::draft::{Draft, DraftKind, DraftSection, DraftTranslation, section_code, split_order};
use crate::inline::{LineBuilder, html_marks, line_is_empty, named_tag_marks};
use crate::notice::{Notice, SkipReason, Skipped};
use crate::{Format, ImportOutput, Importer, TextFormat, meta};

const FORMAT: Format = Format::File(TextFormat::OpenLyrics);

pub(crate) fn detect(lower: &str) -> bool {
    lower.contains("openlyrics.info/namespace")
        || (lower.contains("<song") && lower.contains("<properties") && lower.contains("<titles"))
}

/// Imports one OpenLyrics file.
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
                expected: "OpenLyrics".to_owned(),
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
    read_song(root, &mut draft);
    draft.finish(importer, FORMAT, source, None, &mut out);
    out
}

/// Reads a `<song>` element into a draft. Shared with the OpenLP importer
/// for files it keeps in this format.
pub(crate) fn read_song(root: Node<'_, '_>, draft: &mut Draft) {
    let notation = root
        .attribute("chordNotation")
        .unwrap_or("english")
        .to_owned();
    if let Some(modified) = root.attribute("modifiedDate") {
        draft.set_meta(meta::MODIFIED, modified);
    }
    let mut original_language = None;
    for child in elements(root) {
        match child.tag_name().name() {
            "properties" => read_properties(child, draft, &mut original_language),
            "format" | "lyrics" => {}
            "design" => draft.warn(None, Notice::SlideThemeNotImported {}),
            other => draft.set_other(other, &text_of(child)),
        }
    }
    let tags = format_tags(root);
    if let Some(lyrics) = elements(root).find(|n| n.tag_name().name() == "lyrics") {
        let mut reader = LyricsReader {
            notation,
            tags,
            unknown_tags: BTreeSet::new(),
            unknown_structures: BTreeSet::new(),
            comments: Vec::new(),
        };
        reader.read(
            lyrics,
            draft,
            original_language.or_else(|| {
                root.attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
                    .map(str::to_owned)
            }),
        );
        for tag in reader.unknown_tags {
            draft.warn(None, Notice::UnknownFormattingTag { tag });
        }
        for structure in reader.unknown_structures {
            draft.warn(None, Notice::UnknownChordStructure { structure });
        }
        for comment in reader.comments {
            draft.add_comment(&comment);
        }
    }
}

fn elements<'a, 'input>(node: Node<'a, 'input>) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(Node::is_element)
}

/// All the text inside an element, with runs of white space made single
/// spaces.
fn text_of(node: Node<'_, '_>) -> String {
    let text: String = node
        .descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect();
    collapse(&text).trim().to_owned()
}

fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = true;
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    out
}

fn read_properties(
    properties: Node<'_, '_>,
    draft: &mut Draft,
    original_language: &mut Option<String>,
) {
    for property in elements(properties) {
        let text = || text_of(property);
        match property.tag_name().name() {
            "titles" => {
                let mut titles: Vec<Node<'_, '_>> = elements(property).collect();
                // The original title first, keeping the rest in order.
                titles.sort_by_key(|t| t.attribute("original") != Some("true"));
                for title in titles {
                    if title.attribute("original") == Some("true")
                        && let Some(lang) = title.attribute("lang")
                    {
                        *original_language = Some(lang.to_owned());
                    }
                    draft.add_title(&text_of(title));
                }
            }
            "authors" => {
                for author in elements(property) {
                    let name = text_of(author);
                    match author.attribute("type") {
                        Some("words") => draft.add_author(&name, Some(AuthorRole::Words)),
                        Some("music") => draft.add_author(&name, Some(AuthorRole::Music)),
                        Some("translation") => {
                            draft.add_author(&name, Some(AuthorRole::Translation));
                        }
                        Some("arrangement") => draft.push_meta(meta::ARRANGERS, &name),
                        _ => draft.add_author(&name, None),
                    }
                }
            }
            "copyright" => draft.copyright = Some(text()),
            "ccliNo" => draft.ccli = Some(text()),
            "released" => draft.set_meta(meta::RELEASED, &text()),
            "key" => draft.key = Some(text()),
            "tempo" => {
                if property.attribute("type") == Some("text") {
                    draft.set_meta(meta::TEMPO, &text());
                } else {
                    draft.tempo = Some(text());
                }
            }
            "timeSignature" => draft.set_meta(meta::TIME, &text()),
            "publisher" => draft.set_meta(meta::PUBLISHER, &text()),
            "keywords" => draft.set_meta(meta::KEYWORDS, &text()),
            "verseOrder" => {
                let order = split_order(&text());
                if !order.is_empty() {
                    draft.order = Some(order);
                }
            }
            "songbooks" => {
                for book in elements(property) {
                    draft.add_songbook(
                        book.attribute("name").unwrap_or(""),
                        book.attribute("entry"),
                    );
                }
            }
            "themes" => {
                for theme in elements(property) {
                    draft.add_topic(&text_of(theme));
                }
            }
            "comments" => {
                for comment in elements(property) {
                    draft.add_comment(&text_of(comment));
                }
            }
            other => draft.set_other(other, &text()),
        }
    }
}

/// The formatting tag definitions in `<format>`, by name. `None` for a tag
/// whose HTML is not understood.
fn format_tags(root: Node<'_, '_>) -> BTreeMap<String, Option<Marks>> {
    let mut tags = BTreeMap::new();
    for tag in root.descendants().filter(|n| {
        n.tag_name().name() == "tag"
            && n.parent_element()
                .is_some_and(|p| p.tag_name().name() == "tags")
    }) {
        let Some(name) = tag.attribute("name") else {
            continue;
        };
        let open: String = elements(tag)
            .find(|n| n.tag_name().name() == "open")
            .map_or_default(|n| n.descendants().filter_map(|d| d.text()).collect());
        tags.insert(name.to_owned(), html_marks(&open));
    }
    tags
}

struct LyricsReader {
    notation: String,
    tags: BTreeMap<String, Option<Marks>>,
    unknown_tags: BTreeSet<String>,
    unknown_structures: BTreeSet<String>,
    comments: Vec<String>,
}

impl LyricsReader {
    fn read(&mut self, lyrics: Node<'_, '_>, draft: &mut Draft, original: Option<String>) {
        // The original language: the original title's, else the first
        // verse's.
        let first_language = elements(lyrics)
            .filter(|v| v.attribute("translit").is_none())
            .find_map(|v| v.attribute("lang"))
            .map(str::to_owned);
        // Verses without a language are in the original's when others name
        // theirs: those others are translations.
        let unnamed = elements(lyrics)
            .filter(|v| matches!(v.tag_name().name(), "verse" | "instrument"))
            .any(|v| v.attribute("lang").is_none());
        let original = original
            .filter(|lang| elements(lyrics).any(|v| v.attribute("lang") == Some(lang)))
            .or(if unnamed { None } else { first_language });
        if let Some(lang) = &original {
            draft.language = Some(lang.clone());
        }
        let mut count = 0;
        for verse in elements(lyrics) {
            let kind = verse.tag_name().name();
            if kind != "verse" && kind != "instrument" {
                continue;
            }
            count += 1;
            let name = verse
                .attribute("name")
                .map_or_else(|| format!("v{count}"), str::to_owned);
            let lang = verse.attribute("lang");
            if let Some(script) = verse.attribute("translit") {
                draft.warn(
                    None,
                    Notice::TransliterationSkipped {
                        language: lang.unwrap_or("?").to_owned(),
                        script: script.to_owned(),
                    },
                );
                continue;
            }
            let slides = self.slides(verse, &name);
            if slides.iter().flatten().all(line_is_empty) {
                continue;
            }
            let is_translation = lang.is_some() && original.as_deref() != lang;
            if let (true, Some(lang)) = (is_translation, lang) {
                draft.translations.push(DraftTranslation {
                    language: lang.to_owned(),
                    section: name,
                    slides,
                });
                continue;
            }
            let (section_type, number) = if kind == "instrument" {
                let (_, number) = section_code(&name).unwrap_or((SectionType::Instrumental, None));
                (SectionType::Instrumental, number)
            } else if let Some(code) = section_code(&name) {
                code
            } else {
                draft.warn(
                    Some("/content/sections"),
                    Notice::UnknownSectionType {
                        value: name.clone(),
                    },
                );
                (SectionType::Other, None)
            };
            draft.add_section(DraftSection {
                name,
                section_type,
                number,
                label: None,
                slides,
            });
        }
    }

    /// One slide per `<lines>`, split again at forced page breaks. A
    /// `<lines break="optional">` and the `<lines>` after it share a slide,
    /// with an optional break between them (as OpenLP writes its `[---]`).
    fn slides(&mut self, verse: Node<'_, '_>, name: &str) -> Vec<Slide> {
        let mut slides = Vec::new();
        let mut builder = LineBuilder::new();
        let mut blocks: Vec<Node<'_, '_>> = elements(verse)
            .filter(|n| n.tag_name().name() == "lines")
            .collect();
        // Tolerate lyrics written straight into the verse.
        if blocks.is_empty() {
            blocks.push(verse);
        }
        let mut slide = Slide::new();
        let count = blocks.len();
        for (index, block) in blocks.into_iter().enumerate() {
            self.walk(block, &mut builder, &mut slide, &mut slides, name);
            if builder.is_empty() {
                builder.finish();
            } else {
                slide.push(builder.finish());
            }
            if block.attribute("break") == Some("optional") && index + 1 < count {
                slide.push(opal_model::Line::optional_break());
            } else {
                slides.push(std::mem::take(&mut slide));
            }
        }
        slides
    }

    fn walk(
        &mut self,
        node: Node<'_, '_>,
        builder: &mut LineBuilder,
        slide: &mut Slide,
        slides: &mut Vec<Slide>,
        verse: &str,
    ) {
        for child in node.children() {
            if child.is_text() {
                builder.text(&collapse(child.text().unwrap_or("")));
                continue;
            }
            if !child.is_element() {
                continue;
            }
            match child.tag_name().name() {
                "br" => slide.push(builder.finish()),
                "line" => {
                    self.walk(child, builder, slide, slides, verse);
                    slide.push(builder.finish());
                }
                "p" if child
                    .attribute("style")
                    .is_some_and(|s| s.contains("page-break")) =>
                {
                    if !builder.is_empty() {
                        slide.push(builder.finish());
                    }
                    slides.push(std::mem::take(slide));
                }
                "chord" => {
                    let chord = self.chord(child);
                    builder.chord(&chord);
                    self.walk(child, builder, slide, slides, verse);
                }
                "beat" => {
                    self.walk(child, builder, slide, slides, verse);
                    builder.text(" ");
                }
                "tag" => {
                    let name = child.attribute("name").unwrap_or("");
                    let marks = match self.tags.get(name) {
                        Some(Some(marks)) => Some(marks.clone()),
                        _ => named_tag_marks(name),
                    };
                    if marks.is_none() && !name.is_empty() {
                        self.unknown_tags.insert(name.to_owned());
                    }
                    builder.push(marks.unwrap_or_default());
                    self.walk(child, builder, slide, slides, verse);
                    builder.pop();
                }
                "comment" => {
                    let text = text_of(child);
                    if !text.is_empty() {
                        self.comments.push(format!("{verse}: {text}"));
                    }
                }
                _ => self.walk(child, builder, slide, slides, verse),
            }
        }
    }

    fn chord(&mut self, chord: Node<'_, '_>) -> String {
        if let Some(name) = chord.attribute("name") {
            return chord_name(name, &self.notation);
        }
        let Some(root) = chord.attribute("root") else {
            return String::new();
        };
        let root = english_root(root, &self.notation);
        let structure = chord.attribute("structure").unwrap_or("");
        let suffix = if let Some(suffix) = structure_suffix(structure) {
            suffix.to_owned()
        } else {
            self.unknown_structures.insert(structure.to_owned());
            structure.to_owned()
        };
        let bass = chord
            .attribute("bass")
            .map_or_default(|bass| format!("/{}", english_root(bass, &self.notation)));
        format!("{root}{suffix}{bass}")
    }
}

/// OpenLyrics chord structures and the usual chord suffix for each. The
/// first structure with a suffix is the one [`crate::openlyrics_export`]
/// writes for it.
pub(crate) const STRUCTURES: &[(&str, &str)] = &[
    ("", ""),
    ("major", ""),
    ("maj", ""),
    ("power", "5"),
    ("min", "m"),
    ("aug", "aug"),
    ("dim", "dim"),
    ("dom7", "7"),
    ("maj7", "maj7"),
    ("min7", "m7"),
    ("dim7", "dim7"),
    ("halfdim7", "m7b5"),
    ("minmaj7", "m(maj7)"),
    ("augmaj7", "maj7#5"),
    ("aug7", "7#5"),
    ("maj6", "6"),
    ("maj6b", "(b6)"),
    ("min6", "m6"),
    ("min6b", "m(b6)"),
    ("dom9", "9"),
    ("dom9b", "7b9"),
    ("maj9", "maj9"),
    ("min9", "m9"),
    ("minmaj9", "m(maj9)"),
    ("aug9", "9#5"),
    ("halfdim9", "m9b5"),
    ("sus4", "sus4"),
    ("sus2", "sus2"),
    ("add9", "add9"),
];

/// The usual chord suffix for an OpenLyrics chord structure.
fn structure_suffix(structure: &str) -> Option<&'static str> {
    STRUCTURES
        .iter()
        .find(|(name, _)| *name == structure)
        .map(|(_, suffix)| *suffix)
}

/// Note names in each chord notation, with the English name they mean.
const NOTATIONS: &[(&str, &[(&str, &str)])] = &[
    (
        "german",
        &[
            ("Cis", "C#"),
            ("Des", "Db"),
            ("Dis", "D#"),
            ("Es", "Eb"),
            ("Fis", "F#"),
            ("Ges", "Gb"),
            ("Gis", "G#"),
            ("As", "Ab"),
            ("Ais", "A#"),
            ("His", "B#"),
            ("Eis", "E#"),
            ("H", "B"),
            ("B", "Bb"),
        ],
    ),
    (
        "dutch",
        &[
            ("Cis", "C#"),
            ("Des", "Db"),
            ("Dis", "D#"),
            ("Es", "Eb"),
            ("Fis", "F#"),
            ("Ges", "Gb"),
            ("Gis", "G#"),
            ("As", "Ab"),
            ("Ais", "A#"),
            ("Bes", "Bb"),
            ("Bis", "B#"),
            ("Eis", "E#"),
        ],
    ),
    (
        "hungarian",
        &[
            ("Cisz", "C#"),
            ("Desz", "Db"),
            ("Disz", "D#"),
            ("Esz", "Eb"),
            ("Fisz", "F#"),
            ("Gesz", "Gb"),
            ("Gisz", "G#"),
            ("Asz", "Ab"),
            ("Aisz", "A#"),
            ("Hisz", "B#"),
            ("H", "B"),
            ("B", "Bb"),
        ],
    ),
    ("english-b", &[("H#", "B#"), ("H", "B"), ("B", "Bb")]),
    (
        "neolatin",
        &[
            ("Do", "C"),
            ("Re", "D"),
            ("Mi", "E"),
            ("Fa", "F"),
            ("Sol", "G"),
            ("La", "A"),
            ("Si", "B"),
        ],
    ),
];

/// A root written in `notation` as an English note name.
fn english_root(root: &str, notation: &str) -> String {
    let (english, rest) = split_root(root, notation);
    format!("{english}{rest}")
}

/// A chord written in `notation` (`Fis7`, `Hm`) in English (`F#7`, `Bm`).
fn chord_name(name: &str, notation: &str) -> String {
    let (root, rest) = split_root(name.trim(), notation);
    match rest.rfind('/') {
        Some(slash) => {
            let (bass, after) = split_root(&rest[slash + 1..], notation);
            format!("{root}{}/{bass}{after}", &rest[..slash])
        }
        None => format!("{root}{rest}"),
    }
}

fn split_root<'a>(text: &'a str, notation: &str) -> (String, &'a str) {
    if let Some((_, names)) = NOTATIONS.iter().find(|(n, _)| *n == notation) {
        // Longest names first, so `Cis` wins over `C`.
        let mut names: Vec<_> = names.iter().collect();
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        for (name, english) in names {
            if let Some(rest) = text.strip_prefix(name) {
                // `Asus4` is A sus4, not A-flat `us4`.
                if name.ends_with('s') && rest.starts_with("us") {
                    continue;
                }
                // Neolatin roots take `#` and `b` after them.
                return ((*english).to_owned(), rest);
            }
        }
    }
    (String::new(), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chord_names_in_notations() {
        assert_eq!(chord_name("Fis7", "german"), "F#7");
        assert_eq!(chord_name("Hm/Fis", "german"), "Bm/F#");
        assert_eq!(chord_name("B", "german"), "Bb");
        assert_eq!(chord_name("Bes", "dutch"), "Bb");
        assert_eq!(chord_name("Sol#m", "neolatin"), "G#m");
        assert_eq!(chord_name("D/F#", "english"), "D/F#");
    }

    #[test]
    fn structures() {
        assert_eq!(structure_suffix("min7"), Some("m7"));
        assert_eq!(structure_suffix(""), Some(""));
        assert_eq!(structure_suffix("3-5-m7-13"), None);
    }
}
