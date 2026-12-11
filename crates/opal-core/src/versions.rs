//! Kept versions of items, as the command bus shows them, and making an
//! earlier version current again.

use opal_api::ItemVersionInfo;
use opal_library::versions::Version;
use opal_model::{Item, VersionHash};

/// A kept version as `item.list_versions` lists it.
pub(crate) fn info(version: &Version, current: Option<&VersionHash>) -> ItemVersionInfo {
    let history = version.history.clone().unwrap_or_default();
    let copied = history.copied.clone();
    ItemVersionInfo {
        version: version.file.clone(),
        arrived: version.arrived.clone(),
        hash: version.hash.to_string(),
        by: history.by,
        at: history.at.map(|at| at.as_str().to_owned()),
        copied_from: copied.as_ref().map(|c| c.from.clone()),
        copied_by: copied.as_ref().and_then(|c| c.by.clone()),
        copied_at: copied.and_then(|c| c.at.map(|at| at.as_str().to_owned())),
        current: current == Some(&version.hash),
    }
}

/// `chosen`, an earlier version of `current`, ready to save as the item:
/// its words, details and arrangements, keeping any arrangement added
/// since, so restoring never loses one.
pub(crate) fn restore(current: &Item, mut chosen: Item) -> Item {
    if let (Some(now), Some(then)) = (current.body.lyrics(), chosen.body.lyrics_mut()) {
        for variation in &now.variations {
            if !then.variations.iter().any(|v| v.id == variation.id) {
                then.variations.push(variation.clone());
            }
        }
    }
    chosen.id = current.id;
    chosen.history = None;
    chosen
}

/// Whether item files `a` and `b` (as JSON) have the same arrangement
/// `variation` (the first when `None`): the same order, key and
/// languages, or neither has it. Notes don't count.
pub(crate) fn same_arrangement(
    a: &serde_json::Value,
    b: &serde_json::Value,
    variation: Option<&opal_model::VariationId>,
) -> bool {
    arrangement(a, variation) == arrangement(b, variation)
}

fn arrangement(
    item: &serde_json::Value,
    variation: Option<&opal_model::VariationId>,
) -> Option<VersionHash> {
    let bytes = serde_json::to_vec(item).ok()?;
    let item = Item::from_slice(&bytes).ok()?.item;
    let lyrics = item.body.lyrics()?;
    let chosen = match variation {
        Some(id) => lyrics.variations.iter().find(|v| v.id == *id),
        None => lyrics.variations.first(),
    }?;
    Some(opal_model::arrangement_hash(chosen))
}

/// How a detail is shown, from its value in the file.
type Shown = fn(&serde_json::Value) -> String;

/// What differs between `version` and `other`: details first, then each
/// section lined up by name. Notes don't count.
pub(crate) fn compare(version: &Item, other: &Item) -> opal_api::VersionComparison {
    let mut details = compared_details(version, other);
    let empty = opal_model::LyricContent::default();
    let left = version.body.lyrics().unwrap_or(&empty);
    let right = other.body.lyrics().unwrap_or(&empty);
    details.extend(compared_orders(left, right));
    let slides = version.kind() == opal_model::Kind::Slides;
    let looks = slides.then_some(Looks { version, other });
    let sections = compared_sections(left, right, looks);
    let same = details.is_empty() && sections.iter().all(|s| !s.changed);
    opal_api::VersionComparison {
        details,
        sections,
        same,
    }
}

/// The song details that differ.
fn compared_details(version: &Item, other: &Item) -> Vec<opal_api::ComparedDetail> {
    let mut details = Vec::new();
    let a: serde_json::Value =
        serde_json::from_slice(&version.to_canonical_bytes()).unwrap_or_default();
    let b: serde_json::Value =
        serde_json::from_slice(&other.to_canonical_bytes()).unwrap_or_default();
    let fields: [(&str, Shown); 5] = [
        ("title", |item| text(&item["title"])),
        ("authors", |item| {
            joined(&item["core"]["authors"], |a| text(&a["name"]))
        }),
        ("copyright", |item| text(&item["core"]["copyright"])),
        ("ccli", |item| text(&item["core"]["ccli"])),
        ("songbooks", |item| {
            joined(&item["core"]["songbooks"], |book| {
                format!("{} {}", text(&book["name"]), text(&book["entry"]))
                    .trim()
                    .to_owned()
            })
        }),
    ];
    for (field, read) in fields {
        let (left, right) = (read(&a), read(&b));
        if left != right {
            let some = |value: String| (!value.is_empty()).then_some(value);
            details.push(opal_api::ComparedDetail {
                field: field.to_owned(),
                arrangement: None,
                version: some(left),
                other: some(right),
            });
        }
    }
    details
}

/// The arrangements whose order or key differ.
fn compared_orders(
    left: &opal_model::LyricContent,
    right: &opal_model::LyricContent,
) -> Vec<opal_api::ComparedDetail> {
    let mut details = Vec::new();
    let order = |lyrics: &opal_model::LyricContent, variation: &opal_model::Variation| {
        let names: Vec<String> = variation
            .order
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|id| section_name_by_id(lyrics, id))
            .collect();
        let mut shown = names.join(", ");
        if let Some(key) = &variation.key {
            shown = format!("{shown} ({key})");
        }
        shown
    };
    let mut names: Vec<&opal_model::VariationId> = left.variations.iter().map(|v| &v.id).collect();
    names.extend(
        right
            .variations
            .iter()
            .map(|v| &v.id)
            .filter(|id| !left.variations.iter().any(|v| v.id == **id)),
    );
    for id in names {
        let l = left.variations.iter().find(|v| v.id == *id);
        let r = right.variations.iter().find(|v| v.id == *id);
        let same = match (l, r) {
            (Some(l), Some(r)) => {
                opal_model::arrangement_hash(l) == opal_model::arrangement_hash(r)
            }
            _ => false,
        };
        if !same {
            details.push(opal_api::ComparedDetail {
                field: "order".to_owned(),
                arrangement: l.or(r).map(|v| v.name.clone()),
                version: l.map(|v| order(left, v)),
                other: r.map(|v| order(right, v)),
            });
        }
    }
    details
}

/// The two sides of custom slides, for how their sections look.
#[derive(Clone, Copy)]
struct Looks<'a> {
    version: &'a Item,
    other: &'a Item,
}

impl Looks<'_> {
    /// Whether section `mine` of the chosen version looks different from
    /// `theirs` of the other: the theme chosen, its changes for the whole
    /// item, or those for the section.
    fn restyled(self, mine: &opal_model::Section, theirs: &opal_model::Section) -> bool {
        let whole = |item: &Item| {
            item.theme.clone().map(|mut theme| {
                theme.overrides.sections.clear();
                theme
            })
        };
        let section = |item: &Item, section: &opal_model::Section| {
            item.theme
                .as_ref()
                .and_then(|theme| theme.overrides.sections.get(&section.id))
                .cloned()
        };
        whole(self.version) != whole(self.other)
            || section(self.version, mine) != section(self.other, theirs)
    }
}

/// Each section's slides, lined up by name. Blank slides are left out,
/// except of custom slides (`looks`), whose slides show even with no
/// words.
fn compared_sections(
    left: &opal_model::LyricContent,
    right: &opal_model::LyricContent,
    looks: Option<Looks<'_>>,
) -> Vec<opal_api::ComparedSection> {
    let keep_blank = looks.is_some();
    let slides = |section: &opal_model::Section| -> Vec<String> {
        section
            .slides
            .iter()
            .map(|slide| {
                slide
                    .iter()
                    .map(opal_model::Line::plain_text)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .filter(|slide| keep_blank || !slide.trim().is_empty())
            .collect()
    };
    let mut sections = Vec::new();
    for section in &left.sections {
        let name = section_name(section);
        let matched = right.sections.iter().find(|s| section_name(s) == name);
        let (mine, theirs) = (slides(section), matched.map(slides));
        let restyled = looks
            .zip(matched)
            .is_some_and(|(looks, matched)| looks.restyled(section, matched));
        sections.push(opal_api::ComparedSection {
            changed: restyled || theirs.as_ref() != Some(&mine),
            restyled,
            name,
            version: Some(mine),
            other: theirs,
        });
    }
    for section in &right.sections {
        let name = section_name(section);
        if left.sections.iter().any(|s| section_name(s) == name) {
            continue;
        }
        sections.push(opal_api::ComparedSection {
            name,
            version: None,
            other: Some(slides(section)),
            changed: true,
            restyled: false,
        });
    }
    sections
}

/// A section's name as people see it: its label, or its id.
fn section_name(section: &opal_model::Section) -> String {
    section
        .label
        .clone()
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| section.id.as_str().to_owned())
}

fn section_name_by_id(lyrics: &opal_model::LyricContent, id: &opal_model::SectionId) -> String {
    lyrics
        .sections
        .iter()
        .find(|s| s.id == *id)
        .map_or_else(|| id.as_str().to_owned(), section_name)
}

fn text(value: &serde_json::Value) -> String {
    value.as_str().unwrap_or_default().trim().to_owned()
}

fn joined(value: &serde_json::Value, each: fn(&serde_json::Value) -> String) -> String {
    value.as_array().map_or_default(|values| {
        values
            .iter()
            .map(each)
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    })
}

#[cfg(test)]
mod tests {
    use opal_model::Item;
    use serde_json::json;

    /// Custom slides of one section: a slide of words and a blank one,
    /// with `theme` as the item's theme field.
    fn notices(theme: &serde_json::Value) -> Item {
        let mut file = json!({
            "format": "opal-item", "version": 1,
            "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7f20", "kind": "slides",
            "title": "Notices", "core": {}, "metadata": {},
            "content": {"sections": [
                {"id": "notices", "type": "other", "slides": [["Amber river morning"], []]}
            ]}
        });
        if !theme.is_null() {
            file["theme"] = theme.clone();
        }
        Item::from_slice(&serde_json::to_vec(&file).unwrap())
            .unwrap()
            .item
    }

    #[test]
    fn custom_slides_differ_by_how_they_look() {
        let plain = notices(&serde_json::Value::Null);
        let compared = super::compare(&plain, &plain);
        assert!(compared.same);
        assert_eq!(
            compared.sections[0].version.as_ref().map(Vec::len),
            Some(2),
            "a blank custom slide still shows"
        );

        let no_footer =
            notices(&json!({"overrides": {"sections": {"notices": {"footer": false}}}}));
        let compared = super::compare(&plain, &no_footer);
        assert!(!compared.same);
        assert!(compared.sections[0].restyled);
        assert!(compared.sections[0].changed);
    }
}
