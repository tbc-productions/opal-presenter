//! Every message the model's errors name exists in `library.ftl` or `theme.ftl`, and uses
//! only the variables the errors provide.

use crate::support;

use std::collections::{BTreeMap, BTreeSet};

use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use opal_model::resolve::ResolveError;
use opal_model::{LoadError, Problem};

/// The messages in `library.ftl` and `theme.ftl`. Theme messages (ids
/// starting `theme-`) must be in `theme.ftl`, the rest in `library.ftl`.
fn messages() -> BTreeMap<String, BTreeSet<String>> {
    let mut messages = BTreeMap::new();
    for file in ["library.ftl", "theme.ftl"] {
        let source =
            std::fs::read_to_string(support::repo().join("i18n/en-AU").join(file)).unwrap();
        let resource = fluent_syntax::parser::parse(source.as_str())
            .unwrap_or_else(|(_, errors)| panic!("{file} does not parse: {errors:?}"));
        for entry in resource.body {
            let Entry::Message(message) = entry else {
                continue;
            };
            let id = message.id.name;
            assert_eq!(
                id.starts_with("theme-"),
                file == "theme.ftl",
                "`{id}` belongs in {}",
                if file == "theme.ftl" {
                    "library.ftl"
                } else {
                    "theme.ftl"
                }
            );
            let mut variables = BTreeSet::new();
            if let Some(value) = &message.value {
                pattern(value, &mut variables);
            }
            assert!(
                messages.insert(id.to_owned(), variables).is_none(),
                "{id} is defined twice"
            );
        }
    }
    messages
}

fn pattern(pattern: &Pattern<&str>, variables: &mut BTreeSet<String>) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            match expression {
                Expression::Inline(inline) => self::inline(inline, variables),
                Expression::Select { selector, variants } => {
                    self::inline(selector, variables);
                    for variant in variants {
                        self::pattern(&variant.value, variables);
                    }
                }
            }
        }
    }
}

fn inline(inline: &InlineExpression<&str>, variables: &mut BTreeSet<String>) {
    match inline {
        InlineExpression::VariableReference { id } => {
            variables.insert(id.name.to_owned());
        }
        InlineExpression::Placeable { expression } => {
            if let Expression::Inline(inner) = &**expression {
                self::inline(inner, variables);
            }
        }
        _ => {}
    }
}

#[test]
fn every_message_exists_with_known_variables() {
    let messages = messages();
    let all = Problem::FLUENT_IDS
        .iter()
        .chain(LoadError::FLUENT_IDS)
        .chain(ResolveError::FLUENT_IDS)
        .chain(opal_model::theme::Footer::FLUENT_IDS)
        .chain(std::iter::once(&opal_model::theme::SLIDE_NUMBER_FLUENT))
        .chain(std::iter::once(&opal_model::theme::LOOP_PLACE_FLUENT))
        .chain(opal_model::theme::CLOCK_FLUENT.iter());
    let mut used = BTreeSet::new();
    for (id, args) in all {
        let variables = messages.get(*id).unwrap_or_else(|| {
            panic!("`{id}` is missing from i18n/en-AU/library.ftl or theme.ftl")
        });
        for variable in variables {
            assert!(
                args.contains(&variable.as_str()),
                "`{id}` uses ${variable}, which the error does not provide ({args:?})"
            );
        }
        assert!(used.insert(*id), "`{id}` is used by two errors");
    }
    for id in messages.keys() {
        assert!(
            used.contains(id.as_str()) || id.starts_with("library-severity-"),
            "`{id}` is not used by any error"
        );
    }
}

#[test]
fn fluent_args_match_the_declared_variables() {
    let sample = [
        Problem::KeyModeMismatch {
            variation: "v".into(),
            key: "A".into(),
            song_key: "Gm".into(),
        },
        Problem::TooManyLanguages {
            variation: "v".into(),
            count: 3,
        },
    ];
    for problem in sample {
        let declared = Problem::FLUENT_IDS
            .iter()
            .find(|(id, _)| *id == problem.fluent_id())
            .unwrap()
            .1;
        let names: Vec<_> = problem
            .fluent_args()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, declared);
    }
    let error = LoadError::NotJson {
        line: 1,
        column: 2,
        problem: "x".into(),
    };
    assert_eq!(
        error.fluent_args(),
        [("line", "1".to_owned()), ("column", "2".to_owned())]
    );
}
