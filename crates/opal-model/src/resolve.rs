//! Turning a song or slides item and a variation into the slides to show.

use std::collections::BTreeMap;

use crate::ids::{LanguageTag, SectionId, VariationId};
use crate::item::{Body, Item, Kind};
use crate::lyrics::{LyricContent, SectionText, SectionType, Slide, Variation};
use crate::music::{Key, Transposition};
use crate::text::Line;

/// The languages to show: one, or two together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageChoice {
    /// Shown in the theme's main lyrics placeholder.
    pub primary: LanguageTag,
    /// Shown in the secondary lyrics placeholder, if any.
    pub secondary: Option<LanguageTag>,
}

impl LanguageChoice {
    /// One language.
    #[must_use]
    pub const fn one(language: LanguageTag) -> Self {
        Self {
            primary: language,
            secondary: None,
        }
    }

    /// Two languages shown together.
    #[must_use]
    pub const fn two(primary: LanguageTag, secondary: LanguageTag) -> Self {
        Self {
            primary,
            secondary: Some(secondary),
        }
    }
}

/// An item's slides for one variation.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedVariation {
    /// The variation used; `None` when the item has none.
    pub variation: Option<VariationId>,
    /// The key the chords are in, if known.
    pub key: Option<Key>,
    /// Whether the chords were transposed for the variation's key.
    pub transposed: bool,
    /// The slides, in order.
    pub slides: Vec<ResolvedSlide>,
}

/// One slide to show.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSlide {
    /// The section it comes from.
    pub section: SectionId,
    /// The section's type.
    pub section_type: SectionType,
    /// The section's label, if it has one.
    pub label: Option<String>,
    /// The section's position in the variation's order, from 0.
    pub position: usize,
    /// How many times the section appeared earlier in the order: 0 the
    /// first time, 1 for its first repeat.
    pub occurrence: usize,
    /// The slide's index within the section, from 0.
    pub slide_index: usize,
    /// How many slides the section has here.
    pub slide_count: usize,
    /// The main text.
    pub primary: ResolvedText,
    /// The second language's text, when two languages are shown and it
    /// differs from the main text.
    pub secondary: Option<ResolvedText>,
}

/// The text of a slide in one language.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedText {
    /// The language asked for; `None` for the original.
    pub language: Option<LanguageTag>,
    /// Where the text came from.
    pub source: TextSource,
    /// The lines, with chords transposed. Empty when this language has fewer
    /// slides for the section than the other. Optional breaks are taken out
    /// (see `breaks`), so every line here is text.
    pub lines: Vec<Line>,
    /// Where the slide may be split if its text does not fit: each is the
    /// index in `lines` of the first line after an optional break, in order,
    /// never 0 or `lines.len()`. The renderer splits at as few of them as it
    /// needs; author breaks between slides are always kept.
    pub breaks: Vec<usize>,
}

impl ResolvedText {
    /// The text taken from `lines` as written in a slide: optional breaks
    /// become `breaks`, and breaks at the start or end, or next to another,
    /// are dropped.
    #[must_use]
    pub fn from_slide(language: Option<LanguageTag>, source: TextSource, lines: Vec<Line>) -> Self {
        let (lines, breaks) = split_breaks(lines);
        Self {
            language,
            source,
            lines,
            breaks,
        }
    }

    /// The lines between optional breaks, in order. With no breaks, one
    /// part with every line.
    #[must_use]
    pub fn parts(&self) -> Vec<&[Line]> {
        let mut parts = Vec::with_capacity(self.breaks.len() + 1);
        let mut start = 0;
        for &at in &self.breaks {
            parts.push(&self.lines[start..at]);
            start = at;
        }
        parts.push(&self.lines[start..]);
        parts
    }
}

impl ResolvedSlide {
    /// Lines `from..to` of the slide, as a slide of its own: one part of a
    /// slide whose words flow onto more than one. It keeps the slide's
    /// section, place and look, and the optional breaks inside the range.
    /// The second language takes the matching lines
    /// ([`matching_line`]).
    #[must_use]
    pub fn piece(&self, from: usize, to: usize) -> Self {
        let count = self.primary.lines.len();
        let to = to.min(count);
        let from = from.min(to);
        let secondary = self.secondary.as_ref().and_then(|text| {
            let m = text.lines.len();
            let (a, b) = (
                matching_line(from, count, m).min(m),
                matching_line(to, count, m).min(m),
            );
            (a < b).then(|| ResolvedText {
                lines: text.lines[a..b].to_vec(),
                breaks: Vec::new(),
                ..text.clone()
            })
        });
        Self {
            primary: ResolvedText {
                lines: self.primary.lines[from..to].to_vec(),
                breaks: self
                    .primary
                    .breaks
                    .iter()
                    .filter(|&&b| b > from && b < to)
                    .map(|b| b - from)
                    .collect(),
                ..self.primary.clone()
            },
            secondary,
            ..self.clone()
        }
    }
}

/// The second language's line that matches line `line` of `count` lines
/// in the first, when the second has `other` lines: the same line when
/// both have as many, proportionally otherwise. A slide that flows onto
/// more than one cuts the second language here, so each part shows the
/// lines that go with its own.
#[must_use]
pub const fn matching_line(line: usize, count: usize, other: usize) -> usize {
    if other == count || count == 0 {
        line
    } else {
        (line * other + count / 2) / count
    }
}

/// Takes optional breaks out of `lines`, returning the text lines and the
/// index of the line after each useful break.
#[must_use]
pub fn split_breaks(lines: Vec<Line>) -> (Vec<Line>, Vec<usize>) {
    let mut text = Vec::with_capacity(lines.len());
    let mut breaks: Vec<usize> = Vec::new();
    for line in lines {
        if line.is_break() {
            if line.is_optional_break() && !text.is_empty() && breaks.last() != Some(&text.len()) {
                breaks.push(text.len());
            }
        } else {
            text.push(line);
        }
    }
    if breaks.last() == Some(&text.len()) {
        breaks.pop();
    }
    (text, breaks)
}

/// Where a slide's text came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextSource {
    /// The section as written.
    Original,
    /// The variation's override for the section.
    Override,
    /// A translation.
    Translation,
    /// The original (or the variation's override), because the language
    /// asked for has no translation of this section.
    Fallback,
}

impl TextSource {
    /// Whether this is the original language's text.
    #[must_use]
    pub const fn is_original(self) -> bool {
        !matches!(self, Self::Translation)
    }
}

/// Why slides could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    /// The item has no variation with this id.
    #[error("there is no variation called `{variation}`")]
    UnknownVariation {
        /// The id asked for.
        variation: VariationId,
    },
    /// Only songs and slides have variations.
    #[error("a {kind} item has no slides to arrange")]
    NotLyrics {
        /// The item's kind.
        kind: Kind,
    },
}

impl ResolveError {
    /// Every Fluent message these errors use, with their variables.
    pub const FLUENT_IDS: &'static [(&'static str, &'static [&'static str])] = &[
        ("library-resolve-unknown-variation", &["variation"]),
        ("library-resolve-not-lyrics", &["kind"]),
    ];

    /// The Fluent message shown to users.
    #[must_use]
    pub const fn fluent_id(&self) -> &'static str {
        match self {
            Self::UnknownVariation { .. } => "library-resolve-unknown-variation",
            Self::NotLyrics { .. } => "library-resolve-not-lyrics",
        }
    }

    /// The variables for the Fluent message.
    #[must_use]
    pub fn fluent_args(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::UnknownVariation { variation } => vec![("variation", variation.to_string())],
            Self::NotLyrics { kind } => vec![("kind", kind.to_string())],
        }
    }
}

impl Item {
    /// The slides to show for `variation` (the default when `None`) in
    /// `languages` (the variation's own when `None`). See
    /// [`resolve_variation`].
    pub fn resolve(
        &self,
        variation: Option<&VariationId>,
        languages: Option<&LanguageChoice>,
    ) -> Result<ResolvedVariation, ResolveError> {
        let (content, key) = match &self.body {
            Body::Song { core, content } => (content, core.key.as_deref()),
            Body::Slides { content, .. } => (content, None),
            other => return Err(ResolveError::NotLyrics { kind: other.kind() }),
        };
        resolve_variation(content, key, variation, languages)
    }
}

/// The slides to show.
///
/// - `variation` picks the variation; `None` means the first. An item with
///   no variations shows every section once, in order.
/// - The variation's `order` arranges sections, with repeats and omissions.
///   Ids in the order that name no section are skipped (validation reports
///   them).
/// - The variation's overrides replace a section's original text.
/// - If the variation has a `key` and `song_key` is set, chords are
///   transposed from `song_key` to it. Keys that do not parse leave chords
///   as written.
/// - `languages` (or the variation's `languages`) picks the text. A
///   language with no translation of a section shows the original
///   ([`TextSource::Fallback`]). The second language is left out where it
///   would show the same original text as the first.
/// - A section shows as many slides as the longer of its two languages.
pub fn resolve_variation(
    content: &LyricContent,
    song_key: Option<&str>,
    variation: Option<&VariationId>,
    languages: Option<&LanguageChoice>,
) -> Result<ResolvedVariation, ResolveError> {
    let chosen: Option<&Variation> = match variation {
        Some(id) => Some(
            content
                .variation(id)
                .ok_or_else(|| ResolveError::UnknownVariation {
                    variation: id.clone(),
                })?,
        ),
        None => content.default_variation(),
    };

    let order: Vec<&SectionId> = match chosen.and_then(|v| v.order.as_ref()) {
        Some(order) => order.iter().collect(),
        None => content.sections.iter().map(|s| &s.id).collect(),
    };

    let from_variation = chosen.and_then(|v| {
        let mut tags = v.languages.iter();
        tags.next().map(|primary| LanguageChoice {
            primary: primary.clone(),
            secondary: tags.next().cloned(),
        })
    });
    let languages = languages.or(from_variation.as_ref());

    let song_key = song_key.and_then(|k| Key::parse(k).ok());
    let target = chosen
        .and_then(|v| v.key.as_deref())
        .and_then(|k| Key::parse(k).ok());
    let transposition = match (song_key, target) {
        (Some(from), Some(to)) => Some(Transposition::between(from, to)),
        _ => None,
    };
    let transpose = |slide: Option<&Slide>| -> Vec<Line> {
        let lines = slide.map_or(&[][..], Vec::as_slice);
        match &transposition {
            Some(t) => lines.iter().map(|line| line.transposed(t)).collect(),
            None => lines.to_vec(),
        }
    };

    let overrides = chosen.map(|v| &v.overrides);
    let mut seen: BTreeMap<&SectionId, usize> = BTreeMap::new();
    let mut slides = Vec::new();
    for (position, id) in order.into_iter().enumerate() {
        let Some(section) = content.section(id) else {
            continue;
        };
        let occurrence = seen.entry(id).or_default();
        let original = match overrides.and_then(|o| o.get(id)) {
            Some(text) => (&text.slides, TextSource::Override),
            None => (&section.slides, TextSource::Original),
        };
        let primary_language = languages.map(|l| &l.primary);
        let primary = text_in(content, id, primary_language, original);
        let secondary = languages
            .and_then(|l| l.secondary.as_ref())
            .map(|language| (language, text_in(content, id, Some(language), original)))
            .filter(|(_, (_, source))| !(source.is_original() && primary.1.is_original()));
        let count = primary
            .0
            .len()
            .max(secondary.as_ref().map_or(0, |(_, (s, _))| s.len()));
        for slide_index in 0..count {
            slides.push(ResolvedSlide {
                section: id.clone(),
                section_type: section.section_type.clone(),
                label: section.label.clone(),
                position,
                occurrence: *occurrence,
                slide_index,
                slide_count: count,
                primary: ResolvedText::from_slide(
                    primary_language.cloned(),
                    primary.1,
                    transpose(primary.0.get(slide_index)),
                ),
                secondary: secondary.as_ref().map(|(language, (text, source))| {
                    ResolvedText::from_slide(
                        Some((*language).clone()),
                        *source,
                        transpose(text.get(slide_index)),
                    )
                }),
            });
        }
        *occurrence += 1;
    }

    Ok(ResolvedVariation {
        variation: chosen.map(|v| v.id.clone()),
        key: if transposition.is_some() {
            target
        } else {
            song_key
        },
        transposed: transposition.is_some(),
        slides,
    })
}

/// A section's text in `language`: its translation, or the original.
fn text_in<'a>(
    content: &'a LyricContent,
    section: &SectionId,
    language: Option<&LanguageTag>,
    original: (&'a Vec<Slide>, TextSource),
) -> (&'a Vec<Slide>, TextSource) {
    let Some(language) = language else {
        return original;
    };
    if content
        .language
        .as_ref()
        .is_some_and(|l| l.matches(language))
    {
        return original;
    }
    let translation: Option<&SectionText> = content
        .translations
        .iter()
        .find(|(tag, _)| tag.matches(language))
        .and_then(|(_, sections)| sections.get(section));
    translation.map_or((original.0, TextSource::Fallback), |text| {
        (&text.slides, TextSource::Translation)
    })
}
