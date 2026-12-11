//! Every message the importers name exists in `import.ftl` (or, for item
//! warnings, `library.ftl`), and uses only the variables they provide.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use opal_import::{ImportError, Notice, SkipReason};

fn messages() -> BTreeMap<String, BTreeSet<String>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../i18n/en-AU/import.ftl");
    let source = std::fs::read_to_string(path).unwrap();
    let resource = fluent_syntax::parser::parse(source.as_str())
        .unwrap_or_else(|(_, errors)| panic!("import.ftl does not parse: {errors:?}"));
    let mut messages = BTreeMap::new();
    for entry in resource.body {
        let Entry::Message(message) = entry else {
            continue;
        };
        let mut variables = BTreeSet::new();
        if let Some(value) = &message.value {
            pattern(value, &mut variables);
        }
        assert!(
            messages
                .insert(message.id.name.to_owned(), variables)
                .is_none(),
            "{} is defined twice",
            message.id.name
        );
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
fn every_message_exists_with_its_variables() {
    let messages = messages();
    let all = Notice::FLUENT_IDS
        .iter()
        .chain(SkipReason::FLUENT_IDS)
        .chain(ImportError::FLUENT_IDS);
    for (id, fields) in all {
        let used = messages
            .get(*id)
            .unwrap_or_else(|| panic!("{id} is missing from import.ftl"));
        let fields: BTreeSet<String> = fields.iter().map(|f| (*f).to_owned()).collect();
        assert!(
            used.is_subset(&fields),
            "{id} uses {used:?} but only {fields:?} are given"
        );
    }
}
