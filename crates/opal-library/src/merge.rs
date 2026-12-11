//! Adding one copy of a song as a variation of another, to resolve a
//! conflict where both versions are wanted.

use std::collections::BTreeMap;

use opal_model::{
    Body, Item, LyricContent, Section, SectionId, SectionText, Variation, VariationId,
};

/// Why one item cannot be added to another as a variation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MergeError {
    /// One of them is not a song or slides item.
    NotLyrics,
}

/// Adds `from`'s arrangement to `into` as a new variation called `name`,
/// and returns its id.
///
/// - Sections `into` already has with the same slides are shared.
/// - A section `into` has with other slides becomes an override in the new
///   variation, so `into`'s own variations are unchanged.
/// - Sections only `from` has are added to `into`, with their translations.
/// - If `into` had no variations, its current arrangement is kept as a
///   first (default) variation named after its title, so the new one does
///   not become the default. Variations of `into` that showed every section
///   get an explicit order, so they do not pick up the added sections.
/// - For songs, the new variation takes `from`'s key if it differs.
pub(crate) fn add_as_variation(
    into: &mut Item,
    from: &Item,
    name: &str,
) -> Result<VariationId, MergeError> {
    let from_key = from.body.song_core().and_then(|core| core.key.clone());
    let into_key = into.body.song_core().and_then(|core| core.key.clone());
    let into_title = into.title.clone();
    let from_content = from.body.lyrics().ok_or(MergeError::NotLyrics)?;
    if !matches!(
        (&into.body, &from.body),
        (Body::Song { .. }, Body::Song { .. }) | (Body::Slides { .. }, Body::Slides { .. })
    ) {
        return Err(MergeError::NotLyrics);
    }
    let content = into.body.lyrics_mut().ok_or(MergeError::NotLyrics)?;

    if content.variations.is_empty() {
        content.variations.push(Variation {
            id: unique_variation_id(content, "default"),
            name: into_title,
            order: None,
            overrides: BTreeMap::new(),
            key: None,
            languages: Vec::new(),
            extra: opal_model::Extra::new(),
        });
    }

    // Sections are about to be added; variations that show every section
    // must not start showing them.
    let existing: Vec<SectionId> = content.sections.iter().map(|s| s.id.clone()).collect();
    for variation in &mut content.variations {
        if variation.order.is_none() {
            variation.order = Some(existing.clone());
        }
    }

    // The arrangement `from` shows by default.
    let from_default = from_content.default_variation();
    let order: Vec<SectionId> = from_default
        .and_then(|variation| variation.order.clone())
        .unwrap_or_else(|| from_content.sections.iter().map(|s| s.id.clone()).collect());
    let mut overrides = BTreeMap::new();
    for section_id in unique(&order) {
        let Some(theirs) = from_content.section(section_id) else {
            continue;
        };
        // Their default variation may already replace this section's text.
        let slides = from_default
            .and_then(|variation| variation.overrides.get(section_id))
            .map_or_else(|| theirs.slides.clone(), |text| text.slides.clone());
        match content.section(section_id) {
            Some(ours) if ours.slides == slides => {}
            Some(_) => {
                overrides.insert(
                    section_id.clone(),
                    SectionText {
                        slides,
                        extra: opal_model::Extra::new(),
                    },
                );
            }
            None => {
                content.sections.push(Section {
                    slides,
                    ..theirs.clone()
                });
                for (language, sections) in &from_content.translations {
                    if let Some(text) = sections.get(section_id) {
                        content
                            .translations
                            .entry(language.clone())
                            .or_default()
                            .entry(section_id.clone())
                            .or_insert_with(|| text.clone());
                    }
                }
            }
        }
    }

    let id = unique_variation_id(content, &variation_slug(name));
    content.variations.push(Variation {
        id: id.clone(),
        name: name.to_owned(),
        order: Some(order),
        overrides,
        key: from_key.filter(|key| Some(key) != into_key.as_ref()),
        languages: from_default.map_or_else(Vec::new, |v| v.languages.clone()),
        extra: opal_model::Extra::new(),
    });
    Ok(id)
}

fn unique(order: &[SectionId]) -> Vec<&SectionId> {
    let mut seen = Vec::new();
    for id in order {
        if !seen.contains(&id) {
            seen.push(id);
        }
    }
    seen
}

/// A variation id from a name: lowercase ASCII letters and digits joined by
/// hyphens.
fn variation_slug(name: &str) -> String {
    let slug = opal_model::slug::slug(name);
    let ascii: String = slug
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = ascii
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if trimmed.is_empty() {
        "variation".to_owned()
    } else {
        trimmed
    }
}

fn unique_variation_id(content: &LyricContent, base: &str) -> VariationId {
    let taken = |candidate: &str| {
        content
            .variations
            .iter()
            .any(|v| v.id.as_str() == candidate)
    };
    if !taken(base) {
        return base.into();
    }
    // Fewer than `len + 2` numbers are taken, so one of these is free.
    (2..content.variations.len() + 3)
        .map(|n| format!("{base}-{n}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| format!("{base}-x"))
        .into()
}
