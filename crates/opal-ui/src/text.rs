//! The interface's text: every Fluent file it uses, and helpers for the
//! command bus's titles, descriptions and errors.

use opal_api::{ApiError, Meta, Problem};
use opal_i18n::{DEFAULT_LOCALE, Localiser};

/// Every Australian English Fluent file the operator interface shows text
/// from.
pub const FLUENT_EN_AU: &[&str] = &[
    include_str!("../../../i18n/en-AU/opal.ftl"),
    include_str!("../../../i18n/en-AU/commands.ftl"),
    include_str!("../../../i18n/en-AU/docking.ftl"),
    include_str!("../../../i18n/en-AU/output.ftl"),
    include_str!("../../../i18n/en-AU/palette.ftl"),
    include_str!("../../../i18n/en-AU/live.ftl"),
    include_str!("../../../i18n/en-AU/sample.ftl"),
    include_str!("../../../i18n/en-AU/library.ftl"),
    include_str!("../../../i18n/en-AU/storage.ftl"),
    include_str!("../../../i18n/en-AU/library-panel.ftl"),
    include_str!("../../../i18n/en-AU/editor.ftl"),
    include_str!("../../../i18n/en-AU/ribbon.ftl"),
    include_str!("../../../i18n/en-AU/loop-editor.ftl"),
    include_str!("../../../i18n/en-AU/service.ftl"),
    include_str!("../../../i18n/en-AU/bible.ftl"),
    include_str!("../../../i18n/en-AU/dialogs.ftl"),
    include_str!("../../../i18n/en-AU/alerts.ftl"),
    include_str!("../../../i18n/en-AU/import.ftl"),
    include_str!("../../../i18n/en-AU/theme.ftl"),
    include_str!("../../../i18n/en-AU/language-model.ftl"),
];

/// The interface text in the default language.
///
/// # Panics
///
/// If the bundled Fluent files do not load, which the tests rule out.
#[must_use]
pub fn localiser() -> Localiser {
    Localiser::new(DEFAULT_LOCALE, FLUENT_EN_AU).expect("the bundled Fluent files load")
}

/// A command's title, as shown in menus and the palette.
#[must_use]
pub fn title(text: &Localiser, meta: &Meta) -> String {
    text.text(meta.title_key().message)
}

/// A command's help text.
#[must_use]
pub fn description(text: &Localiser, meta: &Meta) -> String {
    let key = meta.description_key();
    text.attribute(key.message, key.attribute.unwrap_or("description"))
}

/// An error as shown to people: its Fluent message, with the error's
/// details as variables. A command is named by its title, never its id.
#[must_use]
pub fn error(text: &Localiser, error: &ApiError) -> String {
    let wire = serde_json::to_value(error).unwrap_or_default();
    let details: Vec<(String, String)> = wire
        .get("details")
        .and_then(serde_json::Value::as_object)
        .map_or_else(Vec::new, |details| {
            details
                .iter()
                .map(|(name, value)| {
                    let value = match value {
                        serde_json::Value::String(id) if name == "command" => opal_api::registry()
                            .get(id)
                            .map_or_else(|| id.clone(), |found| title(text, found.meta())),
                        serde_json::Value::String(text) => text.clone(),
                        other => other.to_string(),
                    };
                    (name.clone(), value)
                })
                .collect()
        });
    let mut args: Vec<(&str, &str)> = details
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    // What is wrong with an item, as a sentence in the operator's language.
    let problem = match error {
        ApiError::InvalidItem {
            problem,
            problem_id,
            problem_args,
            ..
        } => Some(if problem_id.is_empty() {
            sentence(problem)
        } else {
            let args: Vec<(&str, &str)> = problem_args
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str()))
                .collect();
            text.text_with(problem_id, &args)
        }),
        _ => None,
    };
    if let Some(problem) = &problem {
        args.retain(|(name, _)| *name != "problem");
        args.push(("problem", problem));
    }
    text.text_with(error.fluent_id(), &args)
}

/// `words` as a sentence: a capital first, a full stop last.
fn sentence(words: &str) -> String {
    let mut letters = words.trim().chars();
    let mut made: String = letters
        .next()
        .map_or_default(|first| first.to_uppercase().chain(letters).collect());
    if !made.ends_with(['.', '!', '?']) {
        made.push('.');
    }
    made
}

/// A problem from the library (a file that cannot be read, or something
/// validation found) in the interface's language. A message this version
/// has no text for falls back to the English the core sent.
#[must_use]
pub fn problem(text: &Localiser, problem: &Problem) -> String {
    if !text.has(&problem.fluent_id) {
        return problem.message.clone();
    }
    let args: Vec<(&str, &str)> = problem
        .args
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    text.text_with(&problem.fluent_id, &args)
}

/// What an import imported and left out, from its
/// `library_imported` event: how many were imported with a line of counts by
/// kind, and lines for what was left out (how many, then up to `shown` of
/// them, each with why).
#[must_use]
pub fn import_summary(
    text: &Localiser,
    added: &std::collections::BTreeMap<String, usize>,
    skipped: &[opal_api::ImportSkip],
    not_imported: &std::collections::BTreeMap<String, u64>,
    shown: usize,
) -> (String, Vec<String>) {
    const KINDS: [&str; 7] = [
        "song",
        "slides",
        "theme",
        "bible",
        "media",
        "presentation",
        "service",
    ];
    let mut parts: Vec<String> = KINDS
        .iter()
        .filter_map(|kind| {
            let count = added.get(*kind).copied().filter(|n| *n > 0)?;
            Some(text.text_with(
                &format!("import-count-{kind}"),
                &[("count", &count.to_string())],
            ))
        })
        .collect();
    let others: usize = added
        .iter()
        .filter(|(kind, _)| !KINDS.contains(&kind.as_str()))
        .map(|(_, n)| n)
        .sum();
    if others > 0 {
        parts.push(text.text_with("import-count-other", &[("count", &others.to_string())]));
    }
    let total: usize = added.values().sum();
    let mut summary = text.text_with("import-imported-count", &[("count", &total.to_string())]);
    if !parts.is_empty() {
        summary.push('\n');
        summary.push_str(&parts.join(" · "));
    }
    let mut details = Vec::new();
    for (what, count) in not_imported {
        details.push(text.text_with(
            "import-warning-not-imported",
            &[("what", what), ("count", &count.to_string())],
        ));
    }
    if !skipped.is_empty() {
        details.push(text.text_with("import-left-out", &[("count", &skipped.len().to_string())]));
        for one in skipped.iter().take(shown) {
            let name = one.item.clone().unwrap_or_else(|| {
                one.source
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&one.source)
                    .to_owned()
            });
            details.push(text.text_with(
                "import-left-out-item",
                &[("name", &name), ("reason", &problem(text, &one.reason))],
            ));
        }
        if skipped.len() > shown {
            details.push(text.text_with(
                "import-left-out-more",
                &[("count", &(skipped.len() - shown).to_string())],
            ));
        }
    }
    (summary, details)
}

/// The sample slides offered while there is no library, from
/// `sample.ftl`.
#[must_use]
pub fn sample_slides(text: &Localiser) -> Vec<String> {
    (1..=99)
        .map(|n| format!("sample-slide-{n}"))
        .take_while(|id| text.has(id))
        .map(|id| text.text(&id))
        .collect()
}

#[cfg(test)]
mod tests {
    use opal_api::{ApiError, registry};

    #[test]
    fn every_file_loads_together() {
        let text = super::localiser();
        assert_eq!(text.text("app-name"), "Opal Presenter");
        for descriptor in registry().iter() {
            assert_ne!(
                super::title(&text, descriptor.meta()),
                descriptor.meta().fluent_id
            );
        }
    }

    #[test]
    fn errors_fill_in_their_details() {
        let text = super::localiser();
        let shown = super::error(&text, &ApiError::SlideOutOfRange { index: 7, count: 3 });
        assert!(shown.contains("are 3 slides"), "{shown}");
        let shown = super::error(
            &text,
            &ApiError::UnknownPanel {
                panel: opal_api::PanelId::new("lyrics"),
            },
        );
        assert!(shown.contains("lyrics"), "{shown}");
    }

    #[test]
    fn an_item_that_cant_be_saved_says_why_in_plain_words() {
        let text = super::localiser();
        let shown = super::error(
            &text,
            &ApiError::InvalidItem {
                count: 35,
                path: "/assets/3".into(),
                problem: "the asset `blake3:374b` is listed more than once".into(),
                problem_id: "library-problem-duplicate-asset".into(),
                problem_args: [("value".to_owned(), "blake3:374b".to_owned())].into(),
            },
        );
        assert!(!shown.contains("blake3") && !shown.contains('`'), "{shown}");
        assert!(
            shown.contains("The same file is listed more than once.") && shown.contains("35"),
            "{shown}"
        );
        // A problem with no message of its own is still a sentence.
        let shown = super::error(
            &text,
            &ApiError::InvalidItem {
                count: 1,
                path: String::new(),
                problem: "an item is a JSON object".into(),
                problem_id: String::new(),
                problem_args: std::collections::BTreeMap::new(),
            },
        );
        assert!(
            shown.contains("Can’t save. An item is a JSON object."),
            "{shown}"
        );
    }

    #[test]
    fn errors_name_commands_by_their_titles() {
        let text = super::localiser();
        let shown = super::error(
            &text,
            &ApiError::InvalidArguments {
                command: "live.go_to_entry".into(),
                problem: "the service has no entry `e1`".into(),
            },
        );
        assert!(!shown.contains("live.go_to_entry"), "{shown}");
        let shown = super::error(&text, &ApiError::EntryNotFound { entry: "e1".into() });
        assert!(!shown.contains("e1"), "{shown}");
    }

    #[test]
    fn there_are_sample_slides() {
        let slides = super::sample_slides(&super::localiser());
        assert!(slides.len() >= 4);
        assert!(slides[0].contains('\n'), "slides keep their line breaks");
    }
}
