//! Every command and query must be reachable through MCP: exactly one tool
//! offers it, with the registry's argument schema, and the tool list stays
//! short enough for every client.

use opal_api::{DEVELOPER_COMMANDS, Kind, Scope, registry};
use opal_i18n::{DEFAULT_LOCALE, Localiser};
use opal_mcp::tools::{GROUPS, group_of, tools};
use rmcp::model::Tool;
use serde_json::{Map, Value};

fn text() -> Localiser {
    Localiser::new(
        DEFAULT_LOCALE,
        &[include_str!("../../../i18n/en-AU/commands.ftl")],
    )
    .unwrap()
}

/// The ids a tool lists.
fn ids(tool: &Tool) -> Vec<&str> {
    tool.input_schema["properties"]["command"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect()
}

/// The argument schema a tool offers for `id`.
fn variant<'a>(tool: &'a Tool, id: &str) -> Option<&'a Value> {
    tool.input_schema["properties"]["params"]["anyOf"]
        .as_array()?
        .iter()
        .find(|schema| schema["title"] == id)
}

#[test]
fn every_command_has_exactly_one_mcp_tool() {
    let tools = tools(Scope::Edit, true, &text());
    let missing = registry().uncovered(|meta| {
        let offering: Vec<&Tool> = tools.iter().filter(|t| ids(t).contains(&meta.id)).collect();
        let [tool] = offering[..] else {
            return false;
        };
        let schema = registry().get(meta.id).unwrap().args_schema().to_value();
        let same_properties =
            variant(tool, meta.id).and_then(|v| v.get("properties")) == schema.get("properties");
        let described = tool
            .description
            .as_deref()
            .is_some_and(|d| d.contains(&format!("`{}`", meta.id)));
        same_properties && described && group_of(meta.id).is_some_and(|g| g.name == tool.name)
    });
    assert!(missing.is_empty(), "no MCP tool for {missing:?}");
    for descriptor in registry().iter() {
        let id = descriptor.meta().id;
        let groups = GROUPS.iter().filter(|g| g.has(id)).count();
        assert_eq!(groups, 1, "{id} needs exactly one tool");
    }
}

#[test]
fn there_are_few_tools_and_every_client_accepts_them() {
    let text = text();
    let tools = tools(Scope::Edit, true, &text);
    // One more, for plugin commands, joins them when plugins add any.
    assert!(
        tools.len() < 25,
        "keep the tool list short: {}",
        tools.len()
    );
    for tool in &tools {
        assert!(!tool.name.is_empty() && tool.name.len() <= 64);
        assert!(
            tool.name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_'),
            "{} has characters some clients refuse",
            tool.name
        );
        let title = tool.title.as_deref().unwrap();
        assert!(
            !title.starts_with("mcp-tool-"),
            "{} has no title",
            tool.name
        );
        let schema = &tool.input_schema;
        assert_eq!(schema.get("type"), Some(&Value::from("object")));
        // Some clients refuse these at the top of an input schema.
        for key in ["$schema", "anyOf", "oneOf", "allOf"] {
            assert!(!schema.contains_key(key), "{} has {key}", tool.name);
        }
        let json = Value::Object((**schema).clone()).to_string();
        assert!(!json.contains("\"$schema\""), "{}", tool.name);
    }
}

#[test]
fn every_reference_resolves() {
    fn refs(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                if let Some(Value::String(target)) = map.get("$ref") {
                    out.push(target.clone());
                }
                map.values().for_each(|v| refs(v, out));
            }
            Value::Array(items) => items.iter().for_each(|v| refs(v, out)),
            _ => {}
        }
    }
    for tool in tools(Scope::Edit, true, &text()) {
        let schema = Value::Object((*tool.input_schema).clone());
        let mut found = Vec::new();
        refs(&schema, &mut found);
        for target in found {
            let pointer = target.strip_prefix('#').expect("a local reference");
            assert!(
                schema.pointer(pointer).is_some(),
                "{target} in {}",
                tool.name
            );
        }
    }
}

#[test]
fn a_definition_shared_by_commands_is_the_same_type() {
    for group in &GROUPS {
        let mut seen = Map::new();
        for descriptor in group.commands(Scope::Edit, true) {
            let schema = descriptor.args_schema().to_value();
            if let Some(Value::Object(defs)) = schema.get("$defs") {
                for (name, def) in defs {
                    if let Some(earlier) = seen.insert(name.clone(), def.clone()) {
                        assert_eq!(&earlier, def, "{name} in {}", group.name);
                    }
                }
            }
        }
    }
}

#[test]
fn scopes_limit_the_tools_and_their_commands() {
    let text = text();
    for scope in [Scope::Read, Scope::Control, Scope::Edit] {
        for tool in tools(scope, false, &text) {
            let listed = ids(&tool);
            assert!(!listed.is_empty(), "{} has no commands", tool.name);
            for id in &listed {
                let meta = registry().get(id).unwrap().meta();
                assert!(scope.grants(meta.scope), "{scope} sees {id}");
                assert!(
                    !DEVELOPER_COMMANDS.contains(id),
                    "{id} needs developer mode"
                );
            }
            let queries = listed
                .iter()
                .all(|id| registry().get(id).unwrap().meta().kind == Kind::Query);
            let read_only = tool.annotations.as_ref().unwrap().read_only_hint;
            assert_eq!(read_only, Some(queries), "{}", tool.name);
        }
    }
    let read = tools(Scope::Read, false, &text);
    let edit = tools(Scope::Edit, false, &text);
    let count = |tools: &[Tool]| tools.iter().map(|t| ids(t).len()).sum::<usize>();
    assert!(count(&read) < count(&edit));
    // `theme` has only edit commands, so read and control callers don't
    // see it.
    assert!(read.iter().all(|t| t.name != "theme"));
    assert!(edit.iter().any(|t| t.name == "theme"));
    // Developer commands are listed in developer mode.
    let developer = tools(Scope::Edit, true, &text);
    assert_eq!(
        count(&developer),
        registry().iter().count(),
        "everything, in developer mode"
    );
    assert_eq!(count(&developer) - count(&edit), DEVELOPER_COMMANDS.len());
}
