//! A song or slides item as an importer reads it, before it becomes an
//! [`Item`]. Every importer fills a [`Draft`]; [`Draft::finish`] does the
//! shared work: section ids and labels, the verse order as the default
//! variation, translations, checking core fields, metadata and validation.

use std::collections::{BTreeMap, BTreeSet};

use opal_model::validate::validate_item;
use opal_model::{
    AssetRef, Author, AuthorRole, Body, Item, Key, LanguageTag, LyricContent, MetadataKey, Section,
    SectionId, SectionText, SectionType, Slide, SongCore, Songbook, Variation, VariationId,
};
use serde_json::Value;

use crate::inline::{line_is_empty, trim_slide};
use crate::notice::{ImportWarning, Message, Notice, SkipReason, Skipped};
use crate::{Format, ImportOutput, ImportedItem, Importer, meta};

/// Whether the draft is a song or custom slides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DraftKind {
    #[default]
    Song,
    Slides,
}

/// A section as the source names it.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftSection {
    /// The source's name for it, used by the verse order (`v1`, `c`).
    pub name: String,
    pub section_type: SectionType,
    /// The number or letter part of the name (`1`, `2a`), for the label.
    pub number: Option<String>,
    /// A label the source gave explicitly. An empty one means the section
    /// has no label.
    pub label: Option<String>,
    pub slides: Vec<Slide>,
}

/// Translated slides for a section, by the source's section name.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftTranslation {
    pub language: String,
    pub section: String,
    pub slides: Vec<Slide>,
}

/// A named order of sections besides the default, with any sections it
/// shows in other words.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DraftArrangement {
    /// Its name; empty for a numbered one ("Arrangement 2").
    pub name: String,
    /// The source's section names, in display order.
    pub order: Vec<String>,
    /// Other words for a section, by the source's section name.
    pub overrides: Vec<(String, Vec<Slide>)>,
}

#[derive(Debug, Default)]
pub struct Draft {
    pub kind: DraftKind,
    pub title: String,
    pub alternate_titles: Vec<String>,
    pub authors: Vec<Author>,
    pub copyright: Option<String>,
    pub ccli: Option<String>,
    pub key: Option<String>,
    /// Beats per minute as written; anything else is kept in metadata.
    pub tempo: Option<String>,
    pub songbooks: Vec<Songbook>,
    pub topics: Vec<String>,
    /// Comments and notes, which become the item's notes.
    pub comments: Vec<String>,
    /// The source marked it as a favourite.
    pub favourite: bool,
    /// Metadata by full key (see [`meta`]).
    pub metadata: BTreeMap<&'static str, Value>,
    /// Leftovers for [`meta::OTHER`], by the source's name.
    pub other: BTreeMap<String, Value>,
    pub language: Option<String>,
    pub sections: Vec<DraftSection>,
    /// The verse order, as the source's section names.
    pub order: Option<Vec<String>>,
    /// Named orders besides the default (such as a source's
    /// arrangements). Each becomes a variation after the default.
    pub arrangements: Vec<DraftArrangement>,
    pub translations: Vec<DraftTranslation>,
    pub assets: Vec<AssetRef>,
    /// Warnings, with the field (a JSON Pointer) they are about.
    pub warnings: Vec<(Option<String>, Notice)>,
}

impl Draft {
    pub fn new(kind: DraftKind) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }

    pub fn warn(&mut self, field: Option<&str>, notice: Notice) {
        self.warnings.push((field.map(str::to_owned), notice));
    }

    /// Adds an author, merging a second role for the same person (words
    /// and music become words and music).
    pub fn add_author(&mut self, name: &str, role: Option<AuthorRole>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(existing) = self.authors.iter_mut().find(|a| a.name == name) {
            existing.role = match (existing.role.clone(), role) {
                (Some(AuthorRole::Words), Some(AuthorRole::Music))
                | (Some(AuthorRole::Music), Some(AuthorRole::Words)) => {
                    Some(AuthorRole::WordsAndMusic)
                }
                (None, role) => role,
                (kept, _) => kept,
            };
            return;
        }
        self.authors.push(Author {
            name: name.to_owned(),
            role,
            extra: opal_model::Extra::new(),
        });
    }

    /// Adds a topic once.
    pub fn add_topic(&mut self, topic: &str) {
        let topic = topic.trim();
        if !topic.is_empty() && !self.topics.iter().any(|t| t == topic) {
            self.topics.push(topic.to_owned());
        }
    }

    /// Adds a title, or an alternate title once there is one.
    pub fn add_title(&mut self, title: &str) {
        let title = title.trim();
        if title.is_empty() {
            return;
        }
        if self.title.is_empty() {
            title.clone_into(&mut self.title);
        } else if self.title != title && !self.alternate_titles.iter().any(|t| t == title) {
            self.alternate_titles.push(title.to_owned());
        }
    }

    /// Adds a songbook entry once.
    pub fn add_songbook(&mut self, name: &str, entry: Option<&str>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let entry = entry
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .map(str::to_owned);
        if !self
            .songbooks
            .iter()
            .any(|b| b.name == name && b.entry == entry)
        {
            self.songbooks.push(Songbook {
                name: name.to_owned(),
                entry,
                extra: opal_model::Extra::new(),
            });
        }
    }

    /// Sets a metadata string unless it is empty.
    pub fn set_meta(&mut self, key: &'static str, value: &str) {
        let value = value.trim();
        if !value.is_empty() {
            self.metadata.insert(key, Value::String(value.to_owned()));
        }
    }

    /// Adds a value to a metadata list.
    pub fn push_meta(&mut self, key: &'static str, value: &str) {
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        let entry = self
            .metadata
            .entry(key)
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(list) = entry
            && !list.iter().any(|v| v == value)
        {
            list.push(Value::String(value.to_owned()));
        }
    }

    /// Keeps a source field with no other home in [`meta::OTHER`]. A name
    /// given twice becomes a list.
    pub fn set_other(&mut self, name: &str, value: &str) {
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        let value = Value::String(value.to_owned());
        match self.other.get_mut(name) {
            None => {
                self.other.insert(name.to_owned(), value);
            }
            Some(Value::Array(list)) => list.push(value),
            Some(first) => {
                let first = first.take();
                self.other
                    .insert(name.to_owned(), Value::Array(vec![first, value]));
            }
        }
    }

    pub fn add_comment(&mut self, comment: &str) {
        let comment = comment.trim();
        if !comment.is_empty() {
            self.comments.push(comment.to_owned());
        }
    }

    /// Adds a section's slides, dropping empty lines at the edges of each
    /// slide and slides with nothing on them.
    /// Adds another copy of this song as an arrangement of it: sections
    /// with the same words are shared, a section with the same name and
    /// other words becomes an override, and sections only the copy has are
    /// added (shown only in its arrangement). The copy's title, when it
    /// differs, becomes an alternate title and names the arrangement.
    /// Returns whether an arrangement was added: a copy with the same
    /// words in the same order adds nothing.
    pub fn add_copy(&mut self, copy: Draft) -> bool {
        let Draft {
            title,
            sections,
            order,
            topics,
            ..
        } = copy;
        let mut overrides = Vec::new();
        let mut added = Vec::new();
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        for section in &sections {
            let key = section.name.to_lowercase();
            let same_words = |s: &&DraftSection| s.slides == section.slides;
            let name = if let Some(own) = self
                .sections
                .iter()
                .filter(same_words)
                .find(|s| s.name.eq_ignore_ascii_case(&section.name))
                .or_else(|| self.sections.iter().find(same_words))
            {
                own.name.clone()
            } else if let Some(own) = self
                .sections
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(&section.name))
            {
                if !overrides
                    .iter()
                    .any(|(name, _): &(String, Vec<Slide>)| name == &own.name)
                {
                    overrides.push((own.name.clone(), section.slides.clone()));
                }
                own.name.clone()
            } else {
                added.push(section.clone());
                section.name.clone()
            };
            names.entry(key).or_insert(name);
        }
        let shown: Vec<String> = order
            .unwrap_or_else(|| sections.iter().map(|s| s.name.clone()).collect())
            .into_iter()
            .filter_map(|name| names.get(&name.to_lowercase()).cloned())
            .collect();
        let own_order = self
            .order
            .clone()
            .unwrap_or_else(|| self.sections.iter().map(|s| s.name.clone()).collect());
        if overrides.is_empty() && added.is_empty() && shown == own_order {
            return false;
        }
        // The song's own arrangement stays as it was, without the copy's
        // extra sections.
        self.order = Some(own_order);
        for section in added {
            self.add_section(section);
        }
        let title = title.trim();
        let name = if title == self.title {
            String::new()
        } else {
            self.add_title(title);
            title.to_owned()
        };
        for topic in &topics {
            self.add_topic(topic);
        }
        self.arrangements.push(DraftArrangement {
            name,
            order: shown,
            overrides,
        });
        true
    }

    pub fn add_section(&mut self, mut section: DraftSection) {
        section.slides = clean_slides(section.slides);
        self.sections.push(section);
    }

    /// Builds the item and adds it (or the reason it was skipped) to `out`.
    pub fn finish(
        mut self,
        importer: &mut Importer,
        format: Format,
        source: &str,
        source_id: Option<&str>,
        out: &mut ImportOutput,
    ) {
        let built = self.build(format, source_id);
        let title = (!self.title.is_empty()).then(|| self.title.clone());
        if built.is_err() {
            // Warnings about an item that was not imported would only
            // confuse.
            self.warnings.clear();
        }
        let warn = |out: &mut ImportOutput, field: Option<String>, message: Message| {
            out.warnings.push(ImportWarning {
                source: source.to_owned(),
                item: title.clone(),
                field,
                message,
            });
        };
        let (body, metadata) = match built {
            Ok(parts) => parts,
            Err(reason) => {
                out.skipped.push(Skipped {
                    source: source.to_owned(),
                    item: title.clone(),
                    reason,
                });
                return;
            }
        };
        let mut item = Item::new(importer.next_id(), self.title.clone(), body);
        item.metadata = metadata;
        item.favourite = self.favourite;
        item.notes = (!self.comments.is_empty()).then(|| self.comments.join("\n\n"));
        // The library places the files, and fills in their paths, when it
        // saves the item.
        for asset in std::mem::take(&mut self.assets) {
            item.add_asset(&asset);
        }

        let issues = validate_item(&item);
        if let Some(error) = issues.iter().find(|issue| issue.is_error()) {
            out.skipped.push(Skipped {
                source: source.to_owned(),
                item: title.clone(),
                reason: SkipReason::InvalidItem {
                    problem: error.to_string(),
                },
            });
            return;
        }
        for (field, notice) in std::mem::take(&mut self.warnings) {
            warn(out, field, Message::Import(notice));
        }
        for issue in issues {
            warn(out, Some(issue.path), Message::Item(issue.problem));
        }
        out.items.push(ImportedItem {
            item,
            source: source.to_owned(),
        });
    }

    fn build(
        &mut self,
        format: Format,
        source_id: Option<&str>,
    ) -> Result<(Body, BTreeMap<MetadataKey, Value>), SkipReason> {
        self.sections.retain(|s| !s.slides.is_empty());
        if self.sections.is_empty() {
            return Err(SkipReason::NoContent {});
        }
        if self.title.trim().is_empty() {
            let first = self.sections[0].slides[0]
                .iter()
                .find(|l| !line_is_empty(l))
                .map_or_default(opal_model::Line::plain_text);
            first.trim().clone_into(&mut self.title);
        }
        let content = self.content();
        let mut metadata: BTreeMap<MetadataKey, Value> = BTreeMap::new();
        metadata.insert(meta::SOURCE.into(), Value::String(format.name().to_owned()));
        if let Some(id) = source_id {
            metadata.insert(meta::SOURCE_ID.into(), Value::String(id.to_owned()));
        }
        let core = self.core();
        for (key, value) in std::mem::take(&mut self.metadata) {
            metadata.insert(key.into(), value);
        }
        if !self.other.is_empty() {
            let other = std::mem::take(&mut self.other).into_iter().collect();
            metadata.insert(meta::OTHER.into(), Value::Object(other));
        }
        let body = match self.kind {
            DraftKind::Song => Body::Song { core, content },
            DraftKind::Slides => Body::Slides {
                core: opal_model::Extra::new(),
                content,
            },
        };
        Ok((body, metadata))
    }

    fn core(&mut self) -> SongCore {
        let mut core = SongCore {
            alternate_titles: std::mem::take(&mut self.alternate_titles),
            authors: std::mem::take(&mut self.authors),
            copyright: self
                .copyright
                .take()
                .map(|c| c.trim().to_owned())
                .filter(|c| !c.is_empty()),
            songbooks: std::mem::take(&mut self.songbooks),
            topics: std::mem::take(&mut self.topics),
            ..SongCore::default()
        };
        core.alternate_titles.retain(|t| *t != self.title);
        if let Some(raw) = self.ccli.take() {
            let trimmed = raw.trim().trim_start_matches('#').trim();
            if !trimmed.is_empty() {
                if trimmed.bytes().all(|b| b.is_ascii_digit()) {
                    core.ccli = Some(trimmed.to_owned());
                } else {
                    self.warn(
                        Some("/core/ccli"),
                        Notice::InvalidCcli { value: raw.clone() },
                    );
                    self.set_meta(meta::CCLI, &raw);
                }
            }
        }
        if let Some(raw) = self.key.take()
            && !raw.trim().is_empty()
        {
            if let Some(key) = normalise_key(&raw) {
                core.key = Some(key);
            } else {
                self.warn(Some("/core/key"), Notice::InvalidKey { value: raw.clone() });
                self.set_meta(meta::KEY, &raw);
            }
        }
        if let Some(raw) = self.tempo.take()
            && !raw.trim().is_empty()
        {
            let number = raw
                .trim()
                .trim_end_matches(|c: char| c.is_alphabetic() || c.is_whitespace());
            match number.parse::<f64>() {
                Ok(bpm) if bpm > 0.0 && bpm.is_finite() => core.tempo = Some(bpm),
                _ => {
                    self.warn(
                        Some("/core/tempo"),
                        Notice::InvalidTempo { value: raw.clone() },
                    );
                    self.set_meta(meta::TEMPO, &raw);
                }
            }
        }
        core
    }

    fn content(&mut self) -> LyricContent {
        let mut content = LyricContent::default();
        if let Some(language) = self.language.take() {
            content.language = self.checked_language(&language);
        }
        let translations = self.split_translations();

        // Ids from the source's names, unique and in the allowed
        // characters.
        let mut ids: Vec<SectionId> = Vec::new();
        let mut by_name: BTreeMap<String, SectionId> = BTreeMap::new();
        for (index, section) in self.sections.iter().enumerate() {
            let base = section_id(&section.name, &section.section_type, index);
            let mut id = base.clone();
            let mut n = 2;
            while ids.iter().any(|taken| taken.as_str() == id) {
                id = format!("{base}-{n}");
                n += 1;
            }
            if id != base {
                self.warnings.push((
                    Some("/content/sections".to_owned()),
                    Notice::DuplicateSection {
                        section: section.name.clone(),
                        renamed: id.clone(),
                    },
                ));
            }
            by_name
                .entry(section.name.to_lowercase())
                .or_insert_with(|| SectionId::new(id.clone()));
            ids.push(SectionId::new(id));
        }

        let labels = labels(&self.sections);
        for ((section, id), label) in std::mem::take(&mut self.sections)
            .into_iter()
            .zip(ids)
            .zip(labels)
        {
            content.sections.push(Section {
                id,
                section_type: section.section_type,
                label,
                slides: section.slides,
                extra: opal_model::Extra::new(),
            });
        }

        if let Some(variation) = self.default_variation(&by_name) {
            content.variations.push(variation);
        }
        self.add_arrangements(&by_name, &mut content.variations);

        for translation in translations {
            let Some(language) = self.checked_language(&translation.language) else {
                continue;
            };
            let Some(id) = find_section(&by_name, &translation.section) else {
                continue;
            };
            let sections = content.translations.entry(language).or_default();
            let entry = sections
                .entry(id.clone())
                .or_insert_with(SectionText::default);
            entry.slides.extend(translation.slides);
        }
        content
    }

    /// Translations of sections the original has; translated sections it
    /// does not have become sections of their own.
    fn split_translations(&mut self) -> Vec<DraftTranslation> {
        let names: BTreeSet<String> = self
            .sections
            .iter()
            .map(|s| s.name.to_lowercase())
            .collect();
        let mut translations = Vec::new();
        for translation in std::mem::take(&mut self.translations) {
            let slides = clean_slides(translation.slides);
            if slides.is_empty() {
                continue;
            }
            if names.contains(&translation.section.to_lowercase()) {
                translations.push(DraftTranslation {
                    slides,
                    ..translation
                });
            } else {
                self.warn(
                    Some("/content/sections"),
                    Notice::TranslationWithoutOriginal {
                        section: translation.section.clone(),
                        language: translation.language.clone(),
                    },
                );
                let (section_type, number) =
                    section_code(&translation.section).unwrap_or((SectionType::Other, None));
                self.sections.push(DraftSection {
                    name: translation.section,
                    section_type,
                    number,
                    label: None,
                    slides,
                });
            }
        }

        translations
    }

    /// The verse order as the default variation.
    fn default_variation(&mut self, by_name: &BTreeMap<String, SectionId>) -> Option<Variation> {
        let order = self.order.take()?;
        let mut resolved = Vec::new();
        for name in order {
            match find_section(by_name, &name) {
                Some(id) => resolved.push(id.clone()),
                None => self.warn(
                    Some("/content/variations/0/order"),
                    Notice::UnknownSectionInOrder { section: name },
                ),
            }
        }
        (!resolved.is_empty()).then(|| Variation {
            id: VariationId::from("default"),
            // The name people see for the source's own order; the editor
            // can rename it.
            name: "Default".to_owned(),
            order: Some(resolved),
            overrides: BTreeMap::new(),
            key: None,
            languages: Vec::new(),
            extra: opal_model::Extra::new(),
        })
    }

    /// The named orders as variations. When there is no default order,
    /// a default showing every section once comes first, so an arrangement
    /// doesn't become the default by accident.
    fn add_arrangements(
        &mut self,
        by_name: &BTreeMap<String, SectionId>,
        variations: &mut Vec<Variation>,
    ) {
        let arrangements = std::mem::take(&mut self.arrangements);
        if arrangements.is_empty() {
            return;
        }
        let variation = |id: String, name: String, order: Option<Vec<SectionId>>| Variation {
            id: VariationId::from(id.as_str()),
            name,
            order,
            overrides: BTreeMap::new(),
            key: None,
            languages: Vec::new(),
            extra: opal_model::Extra::new(),
        };
        if variations.is_empty() {
            variations.push(variation("default".to_owned(), "Default".to_owned(), None));
        }
        for arrangement in arrangements {
            let DraftArrangement {
                name,
                order,
                overrides,
            } = arrangement;
            let index = variations.len();
            let mut resolved = Vec::new();
            for section in order {
                match find_section(by_name, &section) {
                    Some(id) => resolved.push(id.clone()),
                    None => self.warn(
                        Some(&format!("/content/variations/{index}/order")),
                        Notice::UnknownSectionInOrder { section },
                    ),
                }
            }
            let base = match opal_model::slug::slug(&name) {
                slug if slug.is_empty() => "arrangement".to_owned(),
                slug => slug,
            };
            let id = opal_model::slug::unique_slug(&base, |candidate| {
                variations.iter().any(|v| v.id.as_str() == candidate)
            });
            let name = match name.trim() {
                "" => format!("Arrangement {index}"),
                name => name.to_owned(),
            };
            let mut variation = variation(id, name, Some(resolved));
            for (section, slides) in overrides {
                if let Some(id) = find_section(by_name, &section) {
                    variation.overrides.insert(
                        id.clone(),
                        SectionText {
                            slides,
                            extra: opal_model::Extra::new(),
                        },
                    );
                }
            }
            variations.push(variation);
        }
    }

    fn checked_language(&mut self, tag: &str) -> Option<LanguageTag> {
        let tag = LanguageTag::new(tag.trim().replace('_', "-"));
        if tag.is_valid() {
            Some(tag)
        } else {
            if !tag.as_str().is_empty() {
                self.warn(
                    Some("/content/language"),
                    Notice::InvalidLanguage {
                        value: tag.to_string(),
                    },
                );
            }
            None
        }
    }
}

fn clean_slides(slides: Vec<Slide>) -> Vec<Slide> {
    slides
        .into_iter()
        .map(trim_slide)
        .filter(|slide| !slide.is_empty())
        .collect()
}

fn find_section<'a>(by_name: &'a BTreeMap<String, SectionId>, name: &str) -> Option<&'a SectionId> {
    let name = name.trim().to_lowercase();
    if let Some(id) = by_name.get(&name) {
        return Some(id);
    }
    // `c` for a song whose only chorus is `c1`, and the reverse.
    if !name.bytes().any(|b| b.is_ascii_digit()) {
        return by_name.get(&format!("{name}1"));
    }
    name.strip_suffix('1').and_then(|bare| by_name.get(bare))
}

/// A section id from the source's name, or from the type and position.
fn section_id(name: &str, section_type: &SectionType, index: usize) -> String {
    let id: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let id = id.trim_matches('-').to_owned();
    if id.is_empty() {
        format!("{}{}", type_letter(section_type), index + 1)
    } else {
        id
    }
}

/// The short letter for a section type, as in OpenLyrics names.
pub fn type_letter(section_type: &SectionType) -> &'static str {
    match section_type {
        SectionType::Verse => "v",
        SectionType::Chorus => "c",
        SectionType::PreChorus => "p",
        SectionType::Bridge => "b",
        SectionType::Intro => "i",
        SectionType::Ending => "e",
        SectionType::Tag => "t",
        SectionType::Instrumental => "s",
        _ => "o",
    }
}

/// Reads a section name such as `v1`, `c`, `p2`, `v1a`, `Verse`, `Chorus 2`
/// or `Pre-Chorus` into a type and number. `None` if the name is not one.
pub fn section_code(name: &str) -> Option<(SectionType, Option<String>)> {
    let name = name.trim();
    let split = name
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(name.len());
    let (word, number) = name.split_at(split);
    let word = word.trim().trim_end_matches([' ', '-', '.', ':']);
    let section_type = section_word(word)?;
    let number = number.trim();
    Some((
        section_type,
        (!number.is_empty()).then(|| number.to_owned()),
    ))
}

/// A section type from a word or OpenLyrics letter, any case.
pub fn section_word(word: &str) -> Option<SectionType> {
    let lower = word.trim().to_lowercase();
    Some(match lower.as_str() {
        "v" | "verse" | "strophe" => SectionType::Verse,
        "c" | "chorus" | "refrain" | "ch" => SectionType::Chorus,
        "p" | "pre-chorus" | "prechorus" | "pre chorus" | "pre" | "pc" => SectionType::PreChorus,
        "b" | "bridge" | "m" | "middle" | "middle 8" => SectionType::Bridge,
        "i" | "intro" | "introduction" => SectionType::Intro,
        "e" | "ending" | "end" | "outro" | "coda" => SectionType::Ending,
        "t" | "tag" | "vamp" => SectionType::Tag,
        "s" | "solo" | "instrumental" | "interlude" | "inst" => SectionType::Instrumental,
        "o" | "other" | "misc" | "custom" => SectionType::Other,
        _ => return None,
    })
}

/// Labels such as "Verse 1", "Chorus" and "Chorus 2". A type's number is
/// left out when it has only one section numbered 1 (or none).
fn labels(sections: &[DraftSection]) -> Vec<Option<String>> {
    sections
        .iter()
        .map(|section| {
            if let Some(label) = &section.label {
                let label = label.trim();
                return (!label.is_empty()).then(|| label.to_owned());
            }
            let word = type_name(&section.section_type);
            let alone = sections
                .iter()
                .filter(|s| s.section_type == section.section_type)
                .count()
                == 1;
            Some(match section.number.as_deref() {
                Some("1") if alone => word.to_owned(),
                Some(number) => format!("{word} {number}"),
                None => word.to_owned(),
            })
        })
        .collect()
}

/// The English name of a section type. Labels are part of the imported
/// content, like the lyrics, so they are written in the song's terms.
fn type_name(section_type: &SectionType) -> &'static str {
    match section_type {
        SectionType::Verse => "Verse",
        SectionType::Chorus => "Chorus",
        SectionType::PreChorus => "Pre-chorus",
        SectionType::Bridge => "Bridge",
        SectionType::Intro => "Intro",
        SectionType::Ending => "Ending",
        SectionType::Tag => "Tag",
        SectionType::Instrumental => "Instrumental",
        _ => "Other",
    }
}

/// A key in the form the format uses (`G`, `F#m`, `Bb`), from the forms
/// sources use (`F♯ minor`, `Bbmaj`, `a`), or `None`.
pub fn normalise_key(raw: &str) -> Option<String> {
    let mut text = raw.trim().replace('♯', "#").replace('♭', "b");
    let lower = text.to_lowercase();
    for (suffix, minor) in [
        (" minor", true),
        ("minor", true),
        ("min", true),
        (" major", false),
        ("major", false),
        ("maj", false),
        ("-moll", true),
        ("-dur", false),
    ] {
        if lower.ends_with(suffix) {
            text.truncate(text.len() - suffix.len());
            if minor {
                text.push('m');
            }
            break;
        }
    }
    let mut chars = text.trim().chars();
    let first = chars.next()?.to_ascii_uppercase();
    let candidate: String = std::iter::once(first).chain(chars).collect();
    Key::parse(&candidate).ok().map(|key| key.to_string())
}

/// Splits a verse order written with spaces or commas.
pub fn split_order(order: &str) -> Vec<String> {
    order
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_codes() {
        assert_eq!(
            section_code("v1"),
            Some((SectionType::Verse, Some("1".into())))
        );
        assert_eq!(section_code("c"), Some((SectionType::Chorus, None)));
        assert_eq!(
            section_code("Pre-Chorus 2"),
            Some((SectionType::PreChorus, Some("2".into())))
        );
        assert_eq!(
            section_code("v1a"),
            Some((SectionType::Verse, Some("1a".into())))
        );
        assert_eq!(section_code("Amazing"), None);
    }

    #[test]
    fn keys() {
        for (raw, key) in [
            ("G", "G"),
            ("F#m", "F#m"),
            ("Bb", "Bb"),
            ("a", "A"),
            ("E♭ major", "Eb"),
            ("C minor", "Cm"),
            ("Dmin", "Dm"),
        ] {
            assert_eq!(normalise_key(raw).as_deref(), Some(key), "{raw}");
        }
        assert_eq!(normalise_key("Hello"), None);
        assert_eq!(normalise_key(""), None);
    }

    #[test]
    fn orders() {
        assert_eq!(split_order(" v1  c1,v2 "), ["v1", "c1", "v2"]);
    }
}
