//! MCP tools, generated from the command bus registry.
//!
//! Every command and query is one tool, named after its id with the dot
//! replaced (`live.next_slide` becomes `live_next_slide`, since some clients
//! accept only letters, digits, `_` and `-`). The input schema is the
//! registry's argument schema, and results are `opal-api` envelopes:
//!
//! ```json
//! { "status": "ok", "result": { "revision": 4, "events": [] } }
//! { "status": "error", "error": { "code": "no_slides", "message": "no slides are loaded" } }
//! ```
//!
//! `output.screenshot` also returns the PNG as image content, and leaves it
//! out of the JSON so it is not sent twice.
//!
//! Once there are many more commands, areas will be gathered into fewer
//! tools (see `docs/architecture.md`); [`tool_name`] is the one place that
//! decides names.

use std::sync::Arc;

use opal_api::{ApiError, Descriptor, Envelope, Kind, Meta, PluginList, Scope, registry};
use opal_core::CoreHandle;
use opal_i18n::Localiser;
use rmcp::model::{CallToolResult, ContentBlock, JsonObject, Tool, ToolAnnotations};
use serde_json::{Map, Value, json};

/// The id whose result carries a PNG.
const SCREENSHOT: &str = "output.screenshot";

/// The MCP tool name for a command or query id.
#[must_use]
pub fn tool_name(id: &str) -> String {
    id.replace('.', "_")
}

/// The command or query behind a tool name.
#[must_use]
pub fn descriptor_for(name: &str) -> Option<&'static Descriptor> {
    registry().iter().find(|d| tool_name(d.meta().id) == name)
}

/// The tool for a command or query id, if it has one. Every registered id
/// does; the coverage test checks it.
#[must_use]
pub fn tool_for(id: &str, text: &Localiser) -> Option<Tool> {
    registry().get(id).map(|descriptor| tool(descriptor, text))
}

/// The tools a caller holding `scope` may use.
#[must_use]
pub fn tools(scope: Scope, text: &Localiser) -> Vec<Tool> {
    registry()
        .iter()
        .filter(|descriptor| scope.grants(descriptor.meta().scope))
        .map(|descriptor| tool(descriptor, text))
        .collect()
}

fn tool(descriptor: &Descriptor, text: &Localiser) -> Tool {
    let meta = descriptor.meta();
    let mut input = descriptor.args_schema().to_value();
    let description = english_description(&input, meta);
    if let Some(object) = input.as_object_mut() {
        // Some clients reject a `$schema` inside a tool's input schema.
        object.remove("$schema");
        object.remove("title");
        object.remove("description");
    }
    let title = text.text(meta.title_key().message);
    let annotations = ToolAnnotations::with_title(title.clone())
        .read_only(meta.kind == Kind::Query)
        .destructive(false);
    let mut tool = Tool::new(tool_name(meta.id), description, Arc::new(object(input)))
        .with_title(title)
        .with_annotations(annotations);
    if meta.id != SCREENSHOT {
        tool = tool.with_raw_output_schema(Arc::new(object(envelope_schema(descriptor))));
    }
    tool
}

/// The schema's description (from the declaration's doc comment), which is
/// written for assistants, plus the scope it needs.
fn english_description(schema: &Value, meta: &Meta) -> String {
    let doc = schema
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    // Drop the "Command id: `…`." line the macro adds for Rust docs.
    let doc: Vec<&str> = doc
        .lines()
        .filter(|line| !line.starts_with("Command id:") && !line.starts_with("Query id:"))
        .collect();
    let doc = doc
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let undo = if meta.undoable { " Can be undone." } else { "" };
    format!("{doc}{undo} Needs the `{}` scope.", meta.scope)
}

/// The result schema wrapped in an envelope.
fn envelope_schema(descriptor: &Descriptor) -> Value {
    let mut result = descriptor.output_schema().to_value();
    let defs = result
        .as_object_mut()
        .and_then(|object| {
            object.remove("$schema");
            object.remove("$defs")
        })
        .unwrap_or_else(|| json!({}));
    json!({
        "type": "object",
        "required": ["status"],
        "properties": {
            "status": { "type": "string", "enum": ["ok", "error"] },
            "result": result,
            "error": {
                "type": "object",
                "description": "Why it failed: a stable `code`, typed `details`, and an English `message`.",
                "required": ["code", "message"],
                "properties": {
                    "code": { "type": "string" },
                    "details": { "type": "object" },
                    "message": { "type": "string" },
                },
            },
        },
        "$defs": defs,
    })
}

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// The tools for the plugin commands in `list` that a caller holding
/// `scope` may run: those of plugins that are on, which need no code.
#[must_use]
pub fn plugin_tools(list: &PluginList, scope: Scope) -> Vec<Tool> {
    list.plugins
        .iter()
        .filter(|plugin| plugin.enabled && scope.grants(plugin.scope))
        .flat_map(|plugin| {
            plugin.commands.iter().map(move |command| {
                let mut input = match &command.args {
                    Value::Object(schema) => schema.clone(),
                    _ => Map::new(),
                };
                input.remove("$schema");
                input
                    .entry("type")
                    .or_insert_with(|| Value::String("object".into()));
                let description = if command.description.is_empty() {
                    format!("{} (from the {} plugin).", command.title, plugin.name)
                } else {
                    format!("{} (From the {} plugin.)", command.description, plugin.name)
                };
                let annotations = ToolAnnotations::with_title(command.title.clone())
                    .read_only(false)
                    .destructive(false);
                Tool::new(tool_name(&command.id), description, Arc::new(input))
                    .with_title(command.title.clone())
                    .with_annotations(annotations)
            })
        })
        .collect()
}

/// The plugin command behind a tool name.
#[must_use]
pub fn plugin_command_for(list: &PluginList, name: &str) -> Option<String> {
    list.plugins
        .iter()
        .flat_map(|plugin| &plugin.commands)
        .find(|command| tool_name(&command.id) == name)
        .map(|command| command.id.clone())
}

/// Runs the tool `name` for a caller holding `scope`.
pub async fn call(
    core: &CoreHandle,
    name: &str,
    arguments: Option<JsonObject>,
    scope: Scope,
) -> CallToolResult {
    let Some(descriptor) = descriptor_for(name) else {
        // A plugin's command runs through `plugin.run`.
        let list = core.ask(opal_api::ListPlugins {}).await.unwrap_or_default();
        let Some(command) = plugin_command_for(&list, name) else {
            return envelope_result(Err(ApiError::UnknownCommand {
                command: name.to_owned(),
            }));
        };
        let args = arguments.map_or_else(|| json!({}), Value::Object);
        return envelope_result(
            core.call(
                "plugin.run",
                json!({ "command": command, "args": args }),
                scope,
            )
            .await,
        );
    };
    let id = descriptor.meta().id;
    let args = arguments.map_or(Value::Null, Value::Object);
    let result = core.call(id, args, scope).await;
    if id == SCREENSHOT
        && let Ok(Value::Object(mut shot)) = result
    {
        let png = shot
            .remove("png")
            .and_then(|png| png.as_str().map(str::to_owned));
        let envelope = json!({ "status": "ok", "result": Value::Object(shot) });
        let mut content = Vec::new();
        if let Some(png) = png {
            content.push(ContentBlock::image(png, "image/png"));
        }
        content.push(ContentBlock::text(envelope.to_string()));
        let mut result = CallToolResult::success(content);
        result.structured_content = Some(envelope);
        return result;
    }
    envelope_result(result)
}

fn envelope_result(result: Result<Value, ApiError>) -> CallToolResult {
    let failed = result.is_err();
    let envelope = serde_json::to_value(Envelope::from(result)).unwrap_or_default();
    let content = vec![ContentBlock::text(envelope.to_string())];
    let mut result = if failed {
        CallToolResult::error(content)
    } else {
        CallToolResult::success(content)
    };
    result.structured_content = Some(envelope);
    result
}

/// What the server tells assistants about itself.
pub const INSTRUCTIONS: &str = "\
Opal Presenter shows slides to an audience. Every tool maps to one command or \
query; results are envelopes: {\"status\": \"ok\", \"result\": ...} or \
{\"status\": \"error\", \"error\": {\"code\", \"details\", \"message\"}}. \
Slide indexes are zero-based. To present: live_load_slides (one string per \
slide, lines separated by \\n), then live_next_slide, live_previous_slide, \
live_go_to_slide, live_blank and live_unblank. live_state shows what is \
loaded and live. output_screenshot returns what the audience sees as a PNG \
image. output_list and output_set_monitor choose the screen the output \
covers.";

#[cfg(test)]
mod plugin_tests {
    use opal_api::{PluginCommand, PluginInfo};

    use super::*;

    fn list(enabled: bool) -> PluginList {
        PluginList {
            plugins: vec![PluginInfo {
                id: "org.example.stream".into(),
                name: "Stream tools".into(),
                enabled,
                scope: Scope::Control,
                commands: vec![
                    PluginCommand {
                        id: "org.example.stream.blank".into(),
                        title: "Blank the stream".into(),
                        ..PluginCommand::default()
                    },
                    PluginCommand {
                        id: "org.example.stream.sync".into(),
                        title: "Sync".into(),
                        ..PluginCommand::default()
                    },
                ],
                ..PluginInfo::default()
            }],
            problems: Vec::new(),
        }
    }

    #[test]
    fn plugin_commands_are_tools_for_callers_with_their_scope() {
        let names = |tools: Vec<Tool>| -> Vec<String> {
            tools.iter().map(|tool| tool.name.to_string()).collect()
        };
        assert_eq!(
            names(plugin_tools(&list(true), Scope::Control)),
            ["org_example_stream_blank", "org_example_stream_sync"]
        );
        assert_eq!(plugin_tools(&list(true), Scope::Read).len(), 0);
        assert_eq!(plugin_tools(&list(false), Scope::Edit).len(), 0);
        assert_eq!(
            plugin_command_for(&list(true), "org_example_stream_blank").as_deref(),
            Some("org.example.stream.blank")
        );
    }
}
