//! Every key the command bus names must exist in the Australian English
//! Fluent files, with the variables the code provides.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use opal_api::{BlankMode, ErrorCode, Scope, registry};

/// A parsed message: whether it has a value, its attributes, and the
/// variables each part refers to.
#[derive(Debug, Default)]
struct Message {
    has_value: bool,
    attributes: BTreeSet<String>,
    variables: BTreeSet<String>,
}

fn en_au() -> BTreeMap<String, Message> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../i18n/en-AU");
    let mut messages = BTreeMap::new();
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("i18n/en-AU exists")
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ftl"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no Fluent files in {}", dir.display());

    for path in files {
        let source = std::fs::read_to_string(&path).unwrap();
        let resource = fluent_syntax::parser::parse(source.as_str())
            .unwrap_or_else(|(_, errors)| panic!("{} does not parse: {errors:?}", path.display()));
        for entry in resource.body {
            let Entry::Message(message) = entry else {
                continue;
            };
            let mut parsed = Message {
                has_value: message.value.is_some(),
                ..Message::default()
            };
            if let Some(value) = &message.value {
                collect_pattern(value, &mut parsed.variables);
            }
            for attribute in &message.attributes {
                parsed.attributes.insert(attribute.id.name.to_owned());
                collect_pattern(&attribute.value, &mut parsed.variables);
            }
            let id = message.id.name.to_owned();
            assert!(
                messages.insert(id.clone(), parsed).is_none(),
                "`{id}` is defined twice (last in {})",
                path.display()
            );
        }
    }
    messages
}

fn collect_pattern(pattern: &Pattern<&str>, variables: &mut BTreeSet<String>) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            collect_expression(expression, variables);
        }
    }
}

fn collect_expression(expression: &Expression<&str>, variables: &mut BTreeSet<String>) {
    match expression {
        Expression::Inline(inline) => collect_inline(inline, variables),
        Expression::Select { selector, variants } => {
            collect_inline(selector, variables);
            for variant in variants {
                collect_pattern(&variant.value, variables);
            }
        }
    }
}

fn collect_inline(inline: &InlineExpression<&str>, variables: &mut BTreeSet<String>) {
    match inline {
        InlineExpression::VariableReference { id } => {
            variables.insert(id.name.to_owned());
        }
        InlineExpression::FunctionReference { arguments, .. } => {
            for argument in &arguments.positional {
                collect_inline(argument, variables);
            }
            for argument in &arguments.named {
                collect_inline(&argument.value, variables);
            }
        }
        InlineExpression::Placeable { expression } => collect_expression(expression, variables),
        _ => {}
    }
}

#[test]
fn every_command_has_a_title_and_description() {
    let messages = en_au();
    for descriptor in registry().iter() {
        let meta = descriptor.meta();
        let title = meta.title_key();
        let description = meta.description_key();
        let message = messages
            .get(title.message)
            .unwrap_or_else(|| panic!("`{}` has no Fluent message `{title}`", meta.id));
        assert!(message.has_value, "`{title}` has no value (the title)");
        assert!(
            message
                .attributes
                .contains(description.attribute.expect("descriptions are attributes")),
            "`{title}` has no `{description}` attribute"
        );
        assert!(
            message.variables.is_empty(),
            "`{title}` uses variables, but titles get none"
        );
    }
}

#[test]
fn every_error_has_a_message_using_only_its_details() {
    let messages = en_au();
    for code in ErrorCode::ALL {
        let id = code.fluent_id();
        let message = messages
            .get(id)
            .unwrap_or_else(|| panic!("error `{code:?}` has no Fluent message `{id}`"));
        assert!(message.has_value, "`{id}` has no value");

        let wire = serde_json::to_value(code.example()).unwrap();
        let details: BTreeSet<String> = wire
            .get("details")
            .and_then(|details| details.as_object())
            .map_or_else(BTreeSet::new, |details| details.keys().cloned().collect());
        let unknown: Vec<_> = message.variables.difference(&details).collect();
        assert!(
            unknown.is_empty(),
            "`{id}` uses {unknown:?}, but the error only has {details:?}"
        );
    }
}

#[test]
fn every_scope_and_blank_mode_has_a_name() {
    let messages = en_au();
    for scope in Scope::ALL {
        let message = messages
            .get(scope.fluent_id())
            .unwrap_or_else(|| panic!("scope `{scope}` has no Fluent message"));
        assert!(message.has_value && message.attributes.contains("description"));
    }
    for mode in BlankMode::ALL {
        let message = messages
            .get(mode.fluent_id())
            .unwrap_or_else(|| panic!("blank mode {mode:?} has no Fluent message"));
        assert!(message.has_value);
    }
}

/// The interface and MCP server look text up through `opal-i18n`, so check
/// that every key resolves there too, with all the en-AU files loaded
/// together as the app loads them.
#[test]
fn every_key_resolves_through_the_localiser() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../i18n/en-AU");
    let sources: Vec<String> = std::fs::read_dir(&dir)
        .expect("i18n/en-AU exists")
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ftl"))
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    let text = opal_i18n::Localiser::new(opal_i18n::DEFAULT_LOCALE, &sources)
        .expect("the en-AU files load together");

    for descriptor in registry().iter() {
        let meta = descriptor.meta();
        let title = meta.title_key();
        let description = meta.description_key();
        let attribute = description.attribute.expect("descriptions are attributes");
        assert!(text.has(title.message), "`{title}` does not resolve");
        assert!(
            text.has_attribute(description.message, attribute),
            "`{description}` does not resolve"
        );
        assert_ne!(text.text(title.message).trim(), "", "`{title}` is blank");
        assert_ne!(
            text.attribute(description.message, attribute).trim(),
            "",
            "`{description}` is blank"
        );
    }
    for id in ErrorCode::ALL
        .iter()
        .map(|code| code.fluent_id())
        .chain(Scope::ALL.iter().map(|scope| scope.fluent_id()))
        .chain(BlankMode::ALL.iter().map(|mode| mode.fluent_id()))
    {
        assert!(text.has(id), "`{id}` does not resolve");
    }
}
