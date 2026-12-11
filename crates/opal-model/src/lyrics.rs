//! The content of songs and custom slides: sections, variations and
//! translations.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::{LanguageTag, SectionId, StyleId, VariationId};
use crate::music::{Chord, Key, Transposition};
use crate::names::named_enum;
use crate::text::Line;

/// A slide: its lines, top to bottom.
pub type Slide = Vec<Line>;

/// The `content` of a `song` or `slides` item.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LyricContent {
    /// The language the sections are written in, if known. Variations and
    /// translations name languages; this one is the original.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<LanguageTag>,
    /// The sections, in the order they were written.
    #[serde(default)]
    pub sections: Vec<Section>,
    /// Named arrangements. The first is the default; with none, the item
    /// shows every section once, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variations: Vec<Variation>,
    /// Translated sections, by language and then section id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translations: BTreeMap<LanguageTag, BTreeMap<SectionId, SectionText>>,
    /// Songs: a cover slide (the title, authors and copyright) before the
    /// words, or not; `None` follows the computer's setting. See
    /// [`crate::cover`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<bool>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A verse, chorus or other part of a song or slides item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// Unique within the item.
    pub id: SectionId,
    /// What kind of section this is.
    #[serde(rename = "type")]
    pub section_type: SectionType,
    /// The label people see, such as "Verse 1". Opal makes one from the
    /// type when there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The section's slides. Two slides show as two slides.
    #[serde(default)]
    pub slides: Vec<Slide>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

named_enum! {
    /// What kind of section a [`Section`] is.
    pub enum SectionType {
        /// A verse.
        Verse = "verse",
        /// A chorus.
        Chorus = "chorus",
        /// A pre-chorus.
        PreChorus = "pre-chorus",
        /// A bridge.
        Bridge = "bridge",
        /// An introduction.
        Intro = "intro",
        /// An ending.
        Ending = "ending",
        /// A tag.
        Tag = "tag",
        /// An instrumental section.
        Instrumental = "instrumental",
        /// Anything else.
        Other = "other",
    }
}

impl SectionType {
    /// The letter that jumps to sections of this type live: V verse,
    /// C chorus, P pre-chorus, B bridge, I intro, E ending, G tag (T
    /// blanks to the background), N instrumental, O anything else.
    #[must_use]
    pub const fn jump_letter(&self) -> char {
        match self {
            Self::Verse => 'V',
            Self::Chorus => 'C',
            Self::PreChorus => 'P',
            Self::Bridge => 'B',
            Self::Intro => 'I',
            Self::Ending => 'E',
            Self::Tag => 'G',
            Self::Instrumental => 'N',
            Self::Other | Self::Unknown(_) => 'O',
        }
    }
}

/// A section's live jump key: its type's letter and the first number in
/// its id, such as `V1` for `v1` or `C` for `c`.
#[must_use]
pub fn jump_key(section_type: &SectionType, id: &str) -> String {
    let number: String = id
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    format!("{}{number}", section_type.jump_letter())
}

/// Replacement or translated text for one section.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SectionText {
    /// The slides.
    #[serde(default)]
    pub slides: Vec<Slide>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A named arrangement of an item's sections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Variation {
    /// Unique within the item.
    pub id: VariationId,
    /// The name people see.
    pub name: String,
    /// Section ids in display order; repeats and omissions are allowed.
    /// With no order, every section shows once, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<SectionId>>,
    /// Replacement slides for sections, for this variation only. They
    /// replace the original language's text; translations are unchanged.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<SectionId, SectionText>,
    /// Chords are transposed from the song's key to this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// One language, or two shown together (the second in the theme's
    /// secondary lyrics placeholder).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<LanguageTag>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl LyricContent {
    /// The section with this id.
    #[must_use]
    pub fn section(&self, id: &SectionId) -> Option<&Section> {
        self.sections.iter().find(|section| &section.id == id)
    }

    /// The variation with this id.
    #[must_use]
    pub fn variation(&self, id: &VariationId) -> Option<&Variation> {
        self.variations.iter().find(|variation| &variation.id == id)
    }

    /// The default variation: the first one.
    #[must_use]
    pub fn default_variation(&self) -> Option<&Variation> {
        self.variations.first()
    }

    /// Every line in the item: sections, overrides and translations.
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        let sections = self.sections.iter().flat_map(|s| s.slides.iter().flatten());
        let overrides = self
            .variations
            .iter()
            .flat_map(|v| v.overrides.values())
            .flat_map(|t| t.slides.iter().flatten());
        let translations = self
            .translations
            .values()
            .flat_map(BTreeMap::values)
            .flat_map(|t| t.slides.iter().flatten());
        sections.chain(overrides).chain(translations)
    }

    /// The first chord Opal can read, in the sections as written.
    #[must_use]
    pub fn first_chord(&self) -> Option<Chord> {
        self.sections
            .iter()
            .flat_map(|s| s.slides.iter().flatten())
            .flat_map(Line::chords)
            .find_map(|chord| Chord::parse(chord).ok())
    }

    /// Transposes every chord: in the sections, the variations' own words
    /// and the translations.
    pub fn transpose_chords(&mut self, transposition: &Transposition) {
        let each = |slides: &mut Vec<Slide>| {
            for line in slides.iter_mut().flatten() {
                *line = line.transposed(transposition);
            }
        };
        for section in &mut self.sections {
            each(&mut section.slides);
        }
        for text in self
            .variations
            .iter_mut()
            .flat_map(|v| v.overrides.values_mut())
        {
            each(&mut text.slides);
        }
        for text in self
            .translations
            .values_mut()
            .flat_map(BTreeMap::values_mut)
        {
            each(&mut text.slides);
        }
    }

    /// Every style the item's runs use.
    #[must_use]
    pub fn styles_used(&self) -> BTreeSet<StyleId> {
        self.lines().flat_map(Line::styles).copied().collect()
    }

    /// The number a new section of `section_type` takes when it goes in
    /// before section `at` (`sections.len()` for the end), so that each
    /// type is numbered in ascending order from the top: one more than the
    /// last section of the type above it that is numbered as Opal numbers
    /// them, or 1.
    #[must_use]
    pub fn number_for_new(&self, section_type: &SectionType, at: usize) -> u32 {
        self.sections
            .iter()
            .take(at)
            .filter(|section| &section.section_type == section_type)
            .filter_map(numbered)
            .map(|(_, number)| number)
            .max()
            .map_or(1, |number| number.saturating_add(1))
    }

    /// Makes room for a new section of `section_type` numbered `number`
    /// before section `at`: each section of that type from `at` on that is
    /// numbered as Opal numbers them (no label of its own, and an id such
    /// as `v3`) and has `number` or more moves one up (`v3` becomes `v4`).
    /// Verse orders, arrangements' own words and translations follow, so
    /// the item shows as it did. A section with a label of its own is left
    /// alone, as is one whose new id another section has. Returns each id
    /// that changed, old to new.
    pub fn renumber_from(
        &mut self,
        section_type: &SectionType,
        at: usize,
        number: u32,
    ) -> BTreeMap<SectionId, SectionId> {
        let mut moving: Vec<(usize, String, u32)> = self
            .sections
            .iter()
            .enumerate()
            .skip(at)
            .filter(|(_, section)| &section.section_type == section_type)
            .filter_map(|(i, section)| numbered(section).map(|(stem, n)| (i, stem, n)))
            .filter(|(_, _, n)| *n >= number)
            .collect();
        // The highest first, so each moves into a number already freed.
        moving.sort_by_key(|entry| std::cmp::Reverse(entry.2));
        let mut renames = BTreeMap::new();
        for (i, stem, n) in moving {
            let new = SectionId::new(format!("{stem}{}", n.saturating_add(1)));
            if self.sections.iter().any(|section| section.id == new) {
                continue;
            }
            let old = std::mem::replace(&mut self.sections[i].id, new.clone());
            renames.insert(old, new);
        }
        self.rename_sections(&renames);
        renames
    }

    /// Gives sections new ids (old to new) wherever the item names them:
    /// verse orders, arrangements' own words and translations. The
    /// sections themselves are renamed by the caller.
    pub fn rename_sections(&mut self, renames: &BTreeMap<SectionId, SectionId>) {
        if renames.is_empty() {
            return;
        }
        let new_id = |id: &SectionId| renames.get(id).cloned().unwrap_or_else(|| id.clone());
        for variation in &mut self.variations {
            if let Some(order) = &mut variation.order {
                for id in order.iter_mut() {
                    *id = new_id(id);
                }
            }
            variation.overrides = std::mem::take(&mut variation.overrides)
                .into_iter()
                .map(|(id, text)| (new_id(&id), text))
                .collect();
        }
        for texts in self.translations.values_mut() {
            *texts = std::mem::take(texts)
                .into_iter()
                .map(|(id, text)| (new_id(&id), text))
                .collect();
        }
    }
}

/// A section numbered as Opal numbers them: no label of its own, and an id
/// that is letters then a number (`v3`), or letters alone for the first of
/// a type (`c`). Its id's letters and its number.
fn numbered(section: &Section) -> Option<(String, u32)> {
    if section.label.is_some() {
        return None;
    }
    let id = section.id.as_str();
    let stem: String = id.chars().take_while(char::is_ascii_lowercase).collect();
    let rest = &id[stem.len()..];
    if stem.is_empty() {
        return None;
    }
    if rest.is_empty() {
        return Some((stem, 1));
    }
    rest.parse::<u32>()
        .ok()
        .filter(|_| rest.chars().all(|c| c.is_ascii_digit()))
        .map(|number| (stem, number))
}

/// Why chords could not be transposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TransposeProblem {
    /// The song has no key and no chord Opal can read, so there is nothing
    /// to transpose.
    #[error("the song has no key and no chords to transpose")]
    NoChords,
    /// An arrangement's key is transposed from the song's key, and the song
    /// has none.
    #[error("the song has no key for the arrangement's key to be transposed from")]
    NoSongKey,
}

/// Moves a whole song by `semitones` (negative for down): every chord, in
/// every section, arrangement and translation, is rewritten and spelled
/// for the new key, and `key` (the song's key) moves with them. A song
/// with no key is transposed from the key its first chord suggests, and
/// keeps no key. Arrangements' keys stay as they are: each is the key that
/// arrangement is played in. Returns the new key.
pub fn transpose_song(
    lyrics: &mut LyricContent,
    key: &mut Option<String>,
    semitones: i32,
) -> Result<Key, TransposeProblem> {
    let known = key.as_deref().and_then(|k| Key::parse(k).ok());
    let from = known
        .or_else(|| lyrics.first_chord().map(|chord| Key::of_chord(&chord)))
        .ok_or(TransposeProblem::NoChords)?;
    let to = from.shifted(semitones);
    lyrics.transpose_chords(&Transposition::between(from, to));
    if known.is_some() {
        *key = Some(to.to_string());
    }
    Ok(to)
}

/// Moves an arrangement's key by `semitones` (negative for down), from
/// its own key or, when it has none, the song's. The chords themselves are
/// unchanged: they are transposed from the song's key to the arrangement's
/// when shown. A key that comes back to the song's own is removed. Returns
/// the key the arrangement is now played in.
pub fn transpose_variation(
    song_key: Option<&str>,
    variation: &mut Variation,
    semitones: i32,
) -> Result<Key, TransposeProblem> {
    let song = song_key
        .and_then(|k| Key::parse(k).ok())
        .ok_or(TransposeProblem::NoSongKey)?;
    let from = variation
        .key
        .as_deref()
        .and_then(|k| Key::parse(k).ok())
        .unwrap_or(song);
    let to = from.shifted(semitones);
    variation.key = (to != song).then(|| to.to_string());
    Ok(to)
}

/// A typed verse order, read with [`parse_order`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TypedOrder {
    /// The sections the tags name, in the order typed.
    pub order: Vec<SectionId>,
    /// Tags that name no section, as typed.
    pub unknown: Vec<String>,
}

/// The tag a typed verse order uses for `section`: its jump key (`V1`,
/// `C`), or its id in capitals when another section has the same jump key.
#[must_use]
pub fn order_tag(sections: &[Section], section: &Section) -> String {
    let key = jump_key(&section.section_type, section.id.as_str());
    let shared = sections
        .iter()
        .filter(|other| jump_key(&other.section_type, other.id.as_str()) == key)
        .count()
        > 1;
    if shared {
        section.id.as_str().to_uppercase()
    } else {
        key
    }
}

/// Writes `order` as typed tags, such as `V1 C V2 C`. Ids that name no
/// section are left out.
#[must_use]
pub fn format_order(sections: &[Section], order: &[SectionId]) -> String {
    order
        .iter()
        .filter_map(|id| sections.iter().find(|section| &section.id == id))
        .map(|section| order_tag(sections, section))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Reads a typed verse order such as `V1 C1 V2 C1 C2`: tags separated by
/// spaces or commas, in any case. A tag is a section's jump key (`V1`,
/// `C`), its id (`v1a`), or a type's letter alone for the first section of
/// that type; `C1` also names a chorus whose key is just `C`.
#[must_use]
pub fn parse_order(sections: &[Section], text: &str) -> TypedOrder {
    let mut typed = TypedOrder::default();
    for tag in text
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|tag| !tag.is_empty())
    {
        match find_tag(sections, tag) {
            Some(section) => typed.order.push(section.id.clone()),
            None => typed.unknown.push(tag.to_owned()),
        }
    }
    typed
}

fn find_tag<'a>(sections: &'a [Section], tag: &str) -> Option<&'a Section> {
    let upper = tag.to_uppercase();
    let key_of = |section: &Section| jump_key(&section.section_type, section.id.as_str());
    let by_tag = sections
        .iter()
        .find(|section| order_tag(sections, section) == upper);
    let by_id = || {
        sections
            .iter()
            .find(|section| section.id.as_str().eq_ignore_ascii_case(tag))
    };
    let by_key = || sections.iter().find(|section| key_of(section) == upper);
    // `C1` for a chorus whose key is `C`, and `C` for the first chorus.
    let loosely = || {
        let letters: String = upper
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .collect();
        let number = &upper[letters.len()..];
        if letters.chars().count() != 1 || !(number.is_empty() || number == "1") {
            return None;
        }
        sections.iter().find(|section| {
            let key = key_of(section);
            key == letters || (number.is_empty() && key.starts_with(letters.as_str()))
        })
    };
    by_tag.or_else(by_id).or_else(by_key).or_else(loosely)
}

#[cfg(test)]
mod order_tests {
    use super::*;

    fn section(id: &str, section_type: SectionType) -> Section {
        Section {
            id: SectionId::new(id),
            section_type,
            label: None,
            slides: Vec::new(),
            extra: Extra::new(),
        }
    }

    fn song() -> Vec<Section> {
        vec![
            section("v1", SectionType::Verse),
            section("c", SectionType::Chorus),
            section("v2", SectionType::Verse),
            section("b1", SectionType::Bridge),
        ]
    }

    fn ids(order: &[SectionId]) -> Vec<&str> {
        order.iter().map(SectionId::as_str).collect()
    }

    fn order(ids: &[&str]) -> Vec<SectionId> {
        ids.iter().map(|id| SectionId::new(*id)).collect()
    }

    #[test]
    fn an_order_is_written_with_jump_keys() {
        let sections = song();
        let order = order(&["v1", "c", "v2", "c", "b1", "gone"]);
        assert_eq!(format_order(&sections, &order), "V1 C V2 C B1");
    }

    #[test]
    fn typed_tags_name_sections() {
        let sections = song();
        let typed = parse_order(&sections, "v1 C1, V2  c b x9 V");
        assert_eq!(ids(&typed.order), ["v1", "c", "v2", "c", "b1", "v1"]);
        assert_eq!(typed.unknown, ["x9"]);
        assert_eq!(parse_order(&sections, "  "), TypedOrder::default());
    }

    #[test]
    fn written_orders_read_back() {
        let sections = song();
        let order = order(&["c", "v2", "b1", "v1", "c"]);
        let text = format_order(&sections, &order);
        assert_eq!(parse_order(&sections, &text).order, order);
    }

    #[test]
    fn sections_sharing_a_key_use_their_ids() {
        let sections = vec![
            section("v1", SectionType::Verse),
            section("v1b", SectionType::Verse),
            section("c1", SectionType::Chorus),
        ];
        let order = order(&["v1b", "c1", "v1"]);
        let text = format_order(&sections, &order);
        assert_eq!(text, "V1B C1 V1");
        assert_eq!(parse_order(&sections, &text).order, order);
    }

    fn lyrics(sections: Vec<Section>, orders: &[&[&str]]) -> LyricContent {
        LyricContent {
            sections,
            variations: orders
                .iter()
                .enumerate()
                .map(|(i, ids)| Variation {
                    id: VariationId::new(format!("a{i}")),
                    name: format!("Arrangement {i}"),
                    order: Some(order(ids)),
                    overrides: BTreeMap::new(),
                    key: None,
                    languages: Vec::new(),
                    extra: Extra::new(),
                })
                .collect(),
            ..LyricContent::default()
        }
    }

    fn section_ids(lyrics: &LyricContent) -> Vec<&str> {
        lyrics.sections.iter().map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn a_new_section_is_numbered_after_those_above_it() {
        let lyrics = lyrics(song(), &[]);
        assert_eq!(lyrics.number_for_new(&SectionType::Verse, 0), 1);
        assert_eq!(lyrics.number_for_new(&SectionType::Verse, 2), 2);
        assert_eq!(lyrics.number_for_new(&SectionType::Verse, 4), 3);
        // A bare `c` is the first chorus.
        assert_eq!(lyrics.number_for_new(&SectionType::Chorus, 4), 2);
        assert_eq!(lyrics.number_for_new(&SectionType::Tag, 4), 1);
    }

    #[test]
    fn inserting_first_moves_every_verse_up() {
        let mut lyrics = lyrics(song(), &[&["v1", "c", "v2", "c", "b1"]]);
        let renames = lyrics.renumber_from(&SectionType::Verse, 0, 1);
        assert_eq!(renames.len(), 2);
        assert_eq!(section_ids(&lyrics), ["v2", "c", "v3", "b1"]);
        // The same sections play in the same order.
        assert_eq!(
            ids(lyrics.variations[0].order.as_ref().unwrap()),
            ["v2", "c", "v3", "c", "b1"]
        );
    }

    #[test]
    fn inserting_in_the_middle_moves_only_those_below() {
        let mut lyrics = lyrics(
            vec![
                section("v1", SectionType::Verse),
                section("v2", SectionType::Verse),
                section("v3", SectionType::Verse),
                section("v4", SectionType::Verse),
            ],
            &[&["v1", "v3", "v4"]],
        );
        // A new verse above Verse 3 becomes Verse 3.
        let number = lyrics.number_for_new(&SectionType::Verse, 2);
        assert_eq!(number, 3);
        lyrics.renumber_from(&SectionType::Verse, 2, number);
        assert_eq!(section_ids(&lyrics), ["v1", "v2", "v4", "v5"]);
        assert_eq!(
            ids(lyrics.variations[0].order.as_ref().unwrap()),
            ["v1", "v4", "v5"]
        );
    }

    #[test]
    fn inserting_last_changes_nothing() {
        let mut lyrics = lyrics(song(), &[&["v1", "c", "v2"]]);
        let before = lyrics.clone();
        let number = lyrics.number_for_new(&SectionType::Verse, 4);
        assert!(
            lyrics
                .renumber_from(&SectionType::Verse, 4, number)
                .is_empty()
        );
        assert_eq!(lyrics, before);
    }

    #[test]
    fn other_types_keep_their_numbers() {
        let mut lyrics = lyrics(
            vec![
                section("v1", SectionType::Verse),
                section("c", SectionType::Chorus),
                section("v2", SectionType::Verse),
                section("c2", SectionType::Chorus),
            ],
            &[&["v1", "c", "v2", "c2"]],
        );
        // A chorus above the first one: `c` becomes `c2` and `c2` `c3`.
        lyrics.renumber_from(&SectionType::Chorus, 1, 1);
        assert_eq!(section_ids(&lyrics), ["v1", "c2", "v2", "c3"]);
        assert_eq!(
            ids(lyrics.variations[0].order.as_ref().unwrap()),
            ["v1", "c2", "v2", "c3"]
        );
    }

    #[test]
    fn a_repeated_section_is_renamed_everywhere() {
        let mut lyrics = lyrics(
            vec![
                section("v1", SectionType::Verse),
                section("c", SectionType::Chorus),
                section("v2", SectionType::Verse),
            ],
            &[&["v1", "c", "v2", "c", "v2", "c"], &["v2", "v1"]],
        );
        lyrics.variations[1]
            .overrides
            .insert(SectionId::new("v2"), SectionText::default());
        let mut french = BTreeMap::new();
        french.insert(SectionId::new("v2"), SectionText::default());
        lyrics.translations.insert(LanguageTag::new("fr"), french);
        lyrics.renumber_from(&SectionType::Verse, 2, 2);
        assert_eq!(
            ids(lyrics.variations[0].order.as_ref().unwrap()),
            ["v1", "c", "v3", "c", "v3", "c"]
        );
        assert_eq!(
            ids(lyrics.variations[1].order.as_ref().unwrap()),
            ["v3", "v1"]
        );
        assert!(
            lyrics.variations[1]
                .overrides
                .contains_key(&SectionId::new("v3"))
        );
        assert!(lyrics.translations[&LanguageTag::new("fr")].contains_key(&SectionId::new("v3")));
    }

    #[test]
    fn a_label_of_its_own_is_left_alone() {
        let mut custom = section("v2", SectionType::Verse);
        custom.label = Some("Verse 2 (women)".into());
        let mut lyrics = lyrics(
            vec![
                section("v1", SectionType::Verse),
                custom,
                section("v3", SectionType::Verse),
            ],
            &[&["v1", "v2", "v3"]],
        );
        lyrics.renumber_from(&SectionType::Verse, 1, 2);
        assert_eq!(section_ids(&lyrics), ["v1", "v2", "v4"]);
        assert_eq!(lyrics.sections[1].label.as_deref(), Some("Verse 2 (women)"));
        assert_eq!(
            ids(lyrics.variations[0].order.as_ref().unwrap()),
            ["v1", "v2", "v4"]
        );
    }
}
