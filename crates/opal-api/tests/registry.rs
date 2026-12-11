//! The registry's invariants: what every command and query must declare.
//!
//! The "every command has an MCP mapping and a UI binding" checks belong in
//! `opal-mcp` and `opal-ui`, which know their own bindings. They should use
//! `Registry::uncovered`, for example:
//!
//! ```ignore
//! let missing = opal_api::registry().uncovered(|meta| tool_for(meta.id).is_some());
//! assert!(missing.is_empty(), "no MCP tool for {missing:?}");
//! ```

use std::collections::BTreeSet;

use opal_api::{
    ApiError, Blank, BlankMode, Command, GoToSlide, Kind, NextSlide, Query, Request, Scope,
    TakeScreenshot, registry,
};
use serde_json::json;

#[test]
fn ids_are_unique_and_well_formed() {
    let mut seen = BTreeSet::new();
    for descriptor in registry().iter() {
        let id = descriptor.meta().id;
        assert!(seen.insert(id), "`{id}` is registered twice");
        let (area, action) = id
            .split_once('.')
            .unwrap_or_else(|| panic!("`{id}` is not `area.action`"));
        for part in [area, action] {
            assert!(
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "`{id}` must be lower-case snake_case"
            );
        }
        assert!(!action.contains('.'), "`{id}` has more than one dot");
    }
}

#[test]
fn fluent_ids_follow_the_ids() {
    for descriptor in registry().iter() {
        let meta = descriptor.meta();
        assert_eq!(meta.fluent_id, meta.expected_fluent_id(), "{}", meta.id);
    }
}

#[test]
fn shortcuts_are_valid_and_unique() {
    let mut seen = BTreeSet::new();
    for descriptor in registry().iter() {
        let meta = descriptor.meta();
        for shortcut in meta.shortcuts {
            shortcut.validate().unwrap();
            assert!(
                seen.insert(shortcut.as_str()),
                "`{shortcut}` is the default for more than one command (last: {})",
                meta.id
            );
        }
    }
}

#[test]
fn only_commands_are_undoable_and_queries_only_read() {
    for descriptor in registry().iter() {
        let meta = descriptor.meta();
        if meta.kind == Kind::Query {
            assert!(!meta.undoable, "query `{}` is marked undoable", meta.id);
            assert_eq!(
                meta.scope,
                Scope::Read,
                "query `{}` needs more than read",
                meta.id
            );
        }
    }
}

#[test]
fn argument_schemas_are_closed_objects() {
    for descriptor in registry().iter() {
        let schema = descriptor.args_schema().to_value();
        let id = descriptor.meta().id;
        assert_eq!(
            schema["type"], "object",
            "`{id}` arguments must be an object"
        );
        assert_eq!(
            schema["additionalProperties"], false,
            "`{id}` must reject unknown arguments"
        );
    }
}

#[test]
fn output_schemas_are_objects() {
    // MCP structured content must be a JSON object.
    for descriptor in registry().iter() {
        let schema = descriptor.output_schema().to_value();
        assert_eq!(schema["type"], "object", "{}", descriptor.meta().id);
    }
}

#[test]
fn command_results_leave_out_the_event_union() {
    // Every command returns a receipt. Its events are described in brief, so
    // the full event and error unions are not sent once per MCP tool.
    for descriptor in registry().commands() {
        let schema = descriptor.output_schema().to_value();
        let defs = schema.get("$defs").and_then(|defs| defs.as_object());
        for name in ["Event", "ApiError"] {
            assert!(
                defs.is_none_or(|defs| !defs.contains_key(name)),
                "{} embeds {name}",
                descriptor.meta().id
            );
        }
        let items = &schema["properties"]["events"]["items"];
        assert_eq!(
            items["required"],
            json!(["type"]),
            "{}",
            descriptor.meta().id
        );
    }

    // The brief form matches what a receipt really holds.
    let receipt = opal_api::Receipt {
        revision: 3,
        events: vec![opal_api::Event::SlidesReplaced { count: 2 }],
    };
    let value = serde_json::to_value(receipt).unwrap();
    assert_eq!(value["events"][0]["type"], "slides_replaced");
}

#[test]
fn parses_by_id() {
    let parsed = registry()
        .parse("live.go_to_slide", json!({ "index": 2 }), Scope::Control)
        .unwrap();
    assert_eq!(parsed, Request::Command(GoToSlide { index: 2 }.into()));

    // Commands without arguments accept null, as MCP clients often send.
    let parsed = registry()
        .parse("live.next_slide", serde_json::Value::Null, Scope::Control)
        .unwrap();
    assert_eq!(parsed, Request::Command(NextSlide {}.into()));

    let parsed = registry()
        .parse("live.blank", json!({}), Scope::Control)
        .unwrap();
    assert_eq!(
        parsed,
        Request::Command(
            Blank {
                mode: BlankMode::Black
            }
            .into()
        )
    );

    let parsed = registry()
        .parse("output.screenshot", json!({}), Scope::Read)
        .unwrap();
    assert_eq!(
        parsed,
        Request::Query(TakeScreenshot { output: None }.into())
    );
}

#[test]
fn rejects_unknown_ids_bad_arguments_and_missing_scope() {
    assert_eq!(
        registry().parse("live.next_song", json!({}), Scope::Edit),
        Err(ApiError::UnknownCommand {
            command: "live.next_song".into()
        })
    );
    assert!(matches!(
        registry().parse("live.go_to_slide", json!({ "index": -1 }), Scope::Edit),
        Err(ApiError::InvalidArguments { .. })
    ));
    assert!(matches!(
        registry().parse("live.next_slide", json!({ "surprise": true }), Scope::Edit),
        Err(ApiError::InvalidArguments { .. })
    ));
    assert_eq!(
        registry().parse("live.next_slide", json!({}), Scope::Read),
        Err(ApiError::PermissionDenied {
            command: "live.next_slide".into(),
            required: Scope::Control
        })
    );
}

#[test]
fn commands_serialise_with_their_ids() {
    let command: Command = GoToSlide { index: 4 }.into();
    let wire = serde_json::to_value(&command).unwrap();
    assert_eq!(
        wire,
        json!({ "command": "live.go_to_slide", "args": { "index": 4 } })
    );
    assert_eq!(serde_json::from_value::<Command>(wire).unwrap(), command);
    assert_eq!(command.id(), "live.go_to_slide");

    let query: Query = TakeScreenshot { output: None }.into();
    assert_eq!(
        serde_json::to_value(&query).unwrap(),
        json!({ "query": "output.screenshot", "args": { "output": null } })
    );
}

#[test]
fn coverage_hook_reports_missing_ids() {
    let missing = registry().uncovered(|meta| meta.area() != "edit");
    assert_eq!(missing, ["edit.undo", "edit.redo"]);
    assert_eq!(registry().uncovered(|_| true), Vec::<&str>::new());
}

#[test]
fn command_list_matches_the_registry() {
    let list = registry().command_list();
    assert_eq!(list.commands.len(), registry().iter().count());
    let first = &list.commands[0];
    assert_eq!(first.id, "live.next_slide");
    assert_eq!(first.title_key, "command-live-next-slide");
    assert_eq!(first.description_key, "command-live-next-slide.description");
    assert_eq!(first.shortcuts, ["Down", "PageDown", "Right"]);
}
