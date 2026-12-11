//! Where in an item a validation issue is, in words: "Verse 1, slide 2"
//! rather than `/content/sections/0/slides/1`, and which of the editor's
//! tabs shows it.

use opal_i18n::Localiser;
use opal_model::Item;

/// The editor's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Title, authors, copyright and custom fields.
    Details,
    /// Sections and their slides.
    Words,
    /// Variations.
    Arrangements,
    /// Translations.
    Translations,
    /// A style's formatting.
    Style,
}

impl Tab {
    /// The tab's position in the editor's tab bar.
    #[must_use]
    pub const fn index(self) -> i32 {
        match self {
            Self::Details => 0,
            Self::Words | Self::Style => 1,
            Self::Arrangements => 2,
            Self::Translations => 3,
        }
    }
}

/// Where an issue is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The tab that shows it.
    pub tab: Tab,
    /// Where, in words.
    pub text: String,
}

/// Describes the JSON Pointer `pointer` into `item`.
#[must_use]
pub fn place(text: &Localiser, item: &Item, pointer: &str) -> Place {
    let parts: Vec<String> = pointer
        .split('/')
        .skip(1)
        .map(|part| part.replace("~1", "/").replace("~0", "~"))
        .collect();
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let number = |part: Option<&&str>| part.and_then(|p| p.parse::<usize>().ok());
    let other = || Place {
        tab: Tab::Details,
        text: text.text("editor-place-other"),
    };
    let lyrics = item.body.lyrics();
    match parts.as_slice() {
        ["title", ..] => Place {
            tab: Tab::Details,
            text: text.text("editor-place-title"),
        },
        ["core", field, ..] => Place {
            tab: Tab::Details,
            text: text.text(&format!("editor-field-{}", field_message(field))),
        },
        ["metadata", key, ..] => Place {
            tab: Tab::Details,
            text: text.text_with("editor-place-metadata", &[("field", key)]),
        },
        ["content", "language", ..] => Place {
            tab: Tab::Words,
            text: text.text("editor-first-language"),
        },
        ["content", "marks", ..] => Place {
            tab: Tab::Style,
            text: text.text("editor-tab-style"),
        },
        ["content", "sections", index, rest @ ..] => {
            let Some(section) = lyrics.and_then(|l| l.sections.get(number(Some(index))?)) else {
                return other();
            };
            let name = section_name(section);
            let slide = number(rest.get(1)).filter(|_| rest.first() == Some(&"slides"));
            let line = number(rest.get(2));
            Place {
                tab: Tab::Words,
                text: match (slide, line) {
                    (Some(slide), Some(line)) => text.text_with(
                        "editor-place-line",
                        &[
                            ("section", &name),
                            ("slide", &(slide + 1).to_string()),
                            ("line", &(line + 1).to_string()),
                        ],
                    ),
                    (Some(slide), None) => text.text_with(
                        "editor-place-slide",
                        &[("section", &name), ("slide", &(slide + 1).to_string())],
                    ),
                    _ => text.text_with("editor-place-section", &[("section", &name)]),
                },
            }
        }
        ["content", "variations", index, ..] => {
            let Some(variation) = lyrics.and_then(|l| l.variations.get(number(Some(index))?))
            else {
                return other();
            };
            Place {
                tab: Tab::Arrangements,
                text: text.text_with("editor-place-variation", &[("variation", &variation.name)]),
            }
        }
        ["content", "translations", language, ..] => Place {
            tab: Tab::Translations,
            text: text.text_with("editor-place-translation", &[("language", language)]),
        },
        _ => other(),
    }
}

/// A section's name as people see it: its label, or its id.
#[must_use]
pub fn section_name(section: &opal_model::Section) -> String {
    section
        .label
        .clone()
        .filter(|label| !label.trim().is_empty())
        .unwrap_or_else(|| section.id.as_str().to_owned())
}

fn field_message(field: &str) -> &str {
    match field {
        "alternateTitles" => "alternate-titles",
        "authors" => "authors",
        "copyright" => "copyright",
        "ccli" => "ccli",
        "key" => "key",
        "tempo" => "tempo",
        "songbooks" => "songbooks",
        "topics" => "topics",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointers_become_words() {
        let text = crate::text::localiser();
        let item = opal_model::Item::from_slice(include_bytes!(
            "../../../../schemas/examples/amazing-grace.opal"
        ))
        .unwrap()
        .item;
        let at = |pointer| place(&text, &item, pointer);
        assert_eq!(at("/title").tab, Tab::Details);
        assert_eq!(at("/core/key").text, "Key");
        let line = at("/content/sections/0/slides/1/0");
        assert_eq!(line.tab, Tab::Words);
        assert_eq!(line.text, "Verse 1, slide 2, line 1");
        assert_eq!(at("/content/sections/0").text, "Verse 1");
        assert_eq!(at("/content/variations/0/key").tab, Tab::Arrangements);
        assert_eq!(at("/content/translations/es/v1").tab, Tab::Translations);
        let other = at("/content/sections/99");
        assert_eq!(other.tab, Tab::Details);
        assert_eq!(other.text, "Elsewhere");
    }
}
