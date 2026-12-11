//! Interface translations (Fluent), Australian English by default.
//!
//! Each area of the interface keeps its text in its own file under
//! `i18n/<locale>/` and passes it in with `include_str!`, so this crate needs
//! no list of files:
//!
//! ```
//! let text = opal_i18n::Localiser::new(
//!     opal_i18n::DEFAULT_LOCALE,
//!     &["greeting = G'day, { $name }!"],
//! )
//! .unwrap();
//! assert_eq!(text.text_with("greeting", &[("name", "Sam")]), "G'day, Sam!");
//! ```

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

/// The interface language used when no other is chosen.
pub const DEFAULT_LOCALE: &str = "en-AU";

/// Looks up interface text by message id.
pub struct Localiser {
    bundle: FluentBundle<FluentResource>,
}

impl std::fmt::Debug for Localiser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Localiser")
            .field("locales", &self.bundle.locales)
            .finish_non_exhaustive()
    }
}

impl Localiser {
    /// Loads Fluent `sources` for `locale`. Fails if the locale is not a
    /// valid language tag, or if a source has a syntax error or repeats a
    /// message id.
    pub fn new(locale: &str, sources: &[&str]) -> Result<Self, String> {
        let language: LanguageIdentifier = locale
            .parse()
            .map_err(|error| format!("`{locale}` is not a language tag: {error}"))?;
        let mut bundle = FluentBundle::new(vec![language]);
        // Unicode isolation marks around placeables show up as boxes in some
        // fonts, and the interface is not mixing text directions yet.
        bundle.set_use_isolating(false);
        for source in sources {
            let resource = FluentResource::try_new((*source).to_owned())
                .map_err(|(_, errors)| format!("Fluent syntax error: {errors:?}"))?;
            bundle
                .add_resource(resource)
                .map_err(|errors| format!("Fluent error: {errors:?}"))?;
        }
        Ok(Self { bundle })
    }

    /// Whether a message with this id exists.
    #[must_use]
    pub fn has(&self, id: &str) -> bool {
        self.bundle
            .get_message(id)
            .is_some_and(|message| message.value().is_some())
    }

    /// Whether the message `id` has this attribute, such as `description`.
    #[must_use]
    pub fn has_attribute(&self, id: &str, attribute: &str) -> bool {
        self.bundle
            .get_message(id)
            .is_some_and(|message| message.get_attribute(attribute).is_some())
    }

    /// The text for `id`. A missing message gives the id itself, so a
    /// mistake shows up on screen rather than as a blank.
    #[must_use]
    pub fn text(&self, id: &str) -> String {
        self.format(id, None)
    }

    /// The text for `id` with `args` filled in. A value written as a whole
    /// number (`3`, `-1`, but not `007`) is passed as a number, so plural
    /// selectors such as `{ $count -> [one] … *[other] … }` work.
    #[must_use]
    pub fn text_with(&self, id: &str, args: &[(&str, &str)]) -> String {
        let mut fluent_args = FluentArgs::new();
        for (name, value) in args {
            fluent_args.set(*name, argument(value));
        }
        self.format(id, Some(&fluent_args))
    }

    /// The text of attribute `attribute` of message `id`, for example the
    /// `.description` under a command's title. A missing attribute gives
    /// `id.attribute`.
    #[must_use]
    pub fn attribute(&self, id: &str, attribute: &str) -> String {
        let Some(attr) = self
            .bundle
            .get_message(id)
            .and_then(|message| message.get_attribute(attribute))
        else {
            return format!("{id}.{attribute}");
        };
        let mut errors = Vec::new();
        self.bundle
            .format_pattern(attr.value(), None, &mut errors)
            .into_owned()
    }

    fn format(&self, id: &str, args: Option<&FluentArgs<'_>>) -> String {
        let Some(pattern) = self.bundle.get_message(id).and_then(|m| m.value()) else {
            return id.to_owned();
        };
        let mut errors = Vec::new();
        self.bundle
            .format_pattern(pattern, args, &mut errors)
            .into_owned()
    }
}

/// A whole number as a Fluent number, anything else as a string.
fn argument(value: &str) -> FluentValue<'_> {
    match value.parse::<i64>() {
        Ok(number) if number.to_string() == value => FluentValue::from(number),
        _ => FluentValue::from(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_messages_show_their_id() {
        let text = Localiser::new(DEFAULT_LOCALE, &["a = Apple"]).unwrap();
        assert!(text.has("a"));
        assert!(!text.has("b"));
        assert_eq!(text.text("a"), "Apple");
        assert_eq!(text.text("b"), "b");
    }

    #[test]
    fn attributes_are_looked_up_by_name() {
        let text =
            Localiser::new(DEFAULT_LOCALE, &["a = Apple\n    .hint = Red or green"]).unwrap();
        assert!(text.has_attribute("a", "hint"));
        assert!(!text.has_attribute("a", "colour"));
        assert!(!text.has_attribute("b", "hint"));
        assert_eq!(text.attribute("a", "hint"), "Red or green");
        assert_eq!(text.attribute("a", "colour"), "a.colour");
    }

    #[test]
    fn whole_numbers_choose_plurals() {
        let text = Localiser::new(
            DEFAULT_LOCALE,
            &["n = { $count ->\n    [one] one item\n   *[other] { $count } items\n}\nv = { $value }"],
        )
        .unwrap();
        assert_eq!(text.text_with("n", &[("count", "1")]), "one item");
        assert_eq!(text.text_with("n", &[("count", "3")]), "3 items");
        assert_eq!(text.text_with("n", &[("count", "lots")]), "lots items");
        assert_eq!(text.text_with("v", &[("value", "007")]), "007");
        assert_eq!(text.text_with("v", &[("value", "1.50")]), "1.50");
    }

    #[test]
    fn bad_sources_are_errors() {
        assert!(Localiser::new(DEFAULT_LOCALE, &["a = 1", "a = 2"]).is_err());
        assert!(Localiser::new(DEFAULT_LOCALE, &["= nope"]).is_err());
        assert!(Localiser::new("not a tag!", &[]).is_err());
    }

    #[test]
    fn the_shipped_files_parse() {
        let text = Localiser::new(
            DEFAULT_LOCALE,
            &[include_str!("../../../i18n/en-AU/opal.ftl")],
        )
        .unwrap();
        assert_eq!(text.text("app-name"), "Opal Presenter");
    }
}
