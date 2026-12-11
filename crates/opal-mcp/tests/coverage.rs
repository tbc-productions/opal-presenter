//! Every command and query must be reachable through MCP: it has a tool,
//! the tool's name leads back to it, and its input schema is the
//! registry's argument schema.

use opal_api::{Scope, registry};
use opal_i18n::{DEFAULT_LOCALE, Localiser};
use opal_mcp::tools::{descriptor_for, tool_for, tool_name, tools};

fn text() -> Localiser {
    Localiser::new(
        DEFAULT_LOCALE,
        &[include_str!("../../../i18n/en-AU/commands.ftl")],
    )
    .unwrap()
}

#[test]
fn every_command_has_an_mcp_tool() {
    let text = text();
    let missing = registry().uncovered(|meta| {
        let Some(tool) = tool_for(meta.id, &text) else {
            return false;
        };
        let round_trip = descriptor_for(&tool.name).is_some_and(|d| d.meta().id == meta.id);
        let schema = registry().get(meta.id).unwrap().args_schema().to_value();
        let same_properties = tool.input_schema.get("properties") == schema.get("properties");
        round_trip && same_properties && tool.description.is_some()
    });
    assert!(missing.is_empty(), "no MCP tool for {missing:?}");
}

#[test]
fn tool_names_suit_every_client() {
    for descriptor in registry().iter() {
        let name = tool_name(descriptor.meta().id);
        assert!(name.len() <= 64, "{name} is too long");
        assert!(
            name.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
            "{name} has characters some clients refuse"
        );
    }
}

#[test]
fn scopes_limit_the_tool_list() {
    let text = text();
    let edit = tools(Scope::Edit, &text);
    assert_eq!(edit.len(), registry().iter().count());
    let read = tools(Scope::Read, &text);
    assert!(read.len() < edit.len());
    assert!(
        read.iter().all(|tool| {
            descriptor_for(&tool.name).is_some_and(|d| d.meta().scope == Scope::Read)
        })
    );
}
