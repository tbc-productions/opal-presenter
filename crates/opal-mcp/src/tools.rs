//! MCP tools, made from the command bus registry.
//!
//! Many MCP clients cope with only a few dozen tools, so commands and
//! queries are grouped by area into a handful of tools ([`GROUPS`]): `live`
//! runs every `live.*` command, `service` every `service.*` one, and so on.
//! A call names the command in full and gives its arguments:
//!
//! ```json
//! { "command": "live.go_to_slide", "params": { "index": 2 } }
//! ```
//!
//! Each tool's input schema lists its commands, and `params` offers every
//! command's own argument schema, titled with its id. A short name
//! (`go_to_slide` on the `live` tool) is read as the tool's own, arguments
//! may be given beside `command` rather than in `params`, and a tool runs
//! any command named in full, not only its own.
//!
//! A tool lists only the commands the caller's scope grants, and is left
//! out when it has none; developer commands are listed only in developer
//! mode. The core checks the scope again on every call. Plugin commands
//! are one more tool, `plugin_command`, which runs them through
//! `plugin.run`.
//!
//! Results are `opal-api` envelopes:
//!
//! ```json
//! { "status": "ok", "result": { "revision": 4, "events": [] } }
//! { "status": "error", "error": { "code": "no_slides", "message": "no slides are loaded" } }
//! ```
//!
//! `output.screenshot` also returns the PNG as image content, and leaves it
//! out of the JSON so it is not sent twice.

use std::fmt::Write as _;
use std::sync::Arc;

use opal_api::{
    ApiError, DEVELOPER_COMMANDS, Descriptor, Envelope, Kind, Meta, PluginList, Scope, registry,
};
use opal_core::CoreHandle;
use opal_i18n::Localiser;
use rmcp::model::{CallToolResult, ContentBlock, JsonObject, Tool, ToolAnnotations};
use serde_json::{Map, Value, json};

/// The id whose result carries a PNG.
const SCREENSHOT: &str = "output.screenshot";

/// The tool that runs plugin commands.
pub const PLUGIN_COMMAND: &str = "plugin_command";

/// One tool: the commands and queries of a few related areas.
#[derive(Debug, Clone, Copy)]
pub struct Group {
    /// The tool's name.
    pub name: &'static str,
    /// The areas (the part of an id before the first dot) whose commands
    /// it runs.
    pub areas: &'static [&'static str],
    /// What it's for, for assistants.
    pub about: &'static str,
}

impl Group {
    /// Whether the command or query `id` belongs here.
    #[must_use]
    pub fn has(&self, id: &str) -> bool {
        self.areas.contains(&area(id))
    }

    /// Everything it offers to a caller holding `scope`, in registry
    /// order. Developer commands are left out unless `developer` is set.
    #[must_use]
    pub fn commands(&self, scope: Scope, developer: bool) -> Vec<&'static Descriptor> {
        registry()
            .iter()
            .filter(|descriptor| {
                let meta = descriptor.meta();
                self.has(meta.id)
                    && scope.grants(meta.scope)
                    && (developer || !DEVELOPER_COMMANDS.contains(&meta.id))
            })
            .collect()
    }

    /// The Fluent message for its title.
    #[must_use]
    pub fn title_key(&self) -> String {
        format!("mcp-tool-{}", self.name.replace('_', "-"))
    }
}

/// Every tool but [`PLUGIN_COMMAND`]. Each area belongs to exactly one; a
/// test checks that every command and query has a tool.
pub const GROUPS: [Group; 13] = [
    Group {
        name: "live",
        areas: &["live", "alerts"],
        about: "The live output: load slides or an item, step through slides, \
                sections and service items, blank and unblank, show alerts and \
                passages, play media and loops, and read what is live \
                (live.state). Saved alerts are here too.",
    },
    Group {
        name: "preview",
        areas: &["preview"],
        about: "The preview: load a service item or library item, pick a slide, \
                set its theme or background, control its media, and send it live \
                (preview.go_live).",
    },
    Group {
        name: "output",
        areas: &["output", "obs", "ndi"],
        about: "Outputs and screens: list them, choose the audience screen and \
                each screen's use, stage, keying and safe area, take a screenshot \
                of what an output shows (output.screenshot returns a PNG image), \
                switch OBS scenes, and see whether the NDI runtime is installed \
                (ndi.status).",
    },
    Group {
        name: "service",
        areas: &["service"],
        about: "The service (order of service): make, open and save it, add, move \
                and remove items, headings, passages and loops, set each item's \
                notes, theme and background, read it (service.state), and export \
                or print the order.",
    },
    Group {
        name: "library",
        areas: &["library", "item"],
        about: "The library of songs, media, presentations, themes and other \
                items: open and create libraries, search (library.search) and \
                match songs (library.match_songs), read, add, save, import and \
                export items, folders, tags and filters, and item versions \
                (item.*).",
    },
    Group {
        name: "loop",
        areas: &["loop", "loops"],
        about: "Loops (several items going round): make one, add, move and remove \
                its items, and set their timing, transition and repeat.",
    },
    Group {
        name: "editor",
        areas: &["editor", "spelling"],
        about: "The item editor: open and close it, read it (editor.state), \
                change slides, transpose and show chords, and spell checking.",
    },
    Group {
        name: "theme",
        areas: &["theme"],
        about: "Themes: change a theme, its layers and background.",
    },
    Group {
        name: "bible",
        areas: &["bible"],
        about: "Bibles: list, install, import, download and remove them, read \
                books and passages, and search the text.",
    },
    Group {
        name: "layout",
        areas: &["layout", "palette"],
        about: "The operator window's layout: show, close, move and resize panels, \
                layout presets, and the command palette.",
    },
    Group {
        name: "settings",
        areas: &["settings", "ccli", "language_model", "mcp"],
        about: "Settings: read (settings.get), change, import and export them; \
                CCLI reporting, the optional language model, and remote access \
                tokens.",
    },
    Group {
        name: "plugin",
        areas: &["plugin"],
        about: "Plugins: list, install, turn on or off, update and remove them, \
                change their settings, and run a plugin's command (plugin.run, \
                or the plugin_command tool).",
    },
    Group {
        name: "app",
        areas: &["app", "commands", "edit"],
        about: "The app: undo and redo, list every command and its shortcuts \
                (commands.list), check for updates, crash reports, the tour and \
                the user guide.",
    },
];

/// The area of an id: the part before the first dot.
fn area(id: &str) -> &str {
    id.split('.').next().unwrap_or(id)
}

/// The tool called `name`.
#[must_use]
pub fn group(name: &str) -> Option<&'static Group> {
    GROUPS.iter().find(|group| group.name == name)
}

/// The tool that offers the command or query `id`.
#[must_use]
pub fn group_of(id: &str) -> Option<&'static Group> {
    GROUPS.iter().find(|group| group.has(id))
}

/// The command a call to `group` names: in full, or without its area
/// when only one of the tool's areas has it.
#[must_use]
pub fn descriptor_for(group: &Group, name: &str) -> Option<&'static Descriptor> {
    registry().get(name).or_else(|| {
        let mut own = group
            .areas
            .iter()
            .filter_map(|area| registry().get(&format!("{area}.{name}")));
        let first = own.next();
        if own.next().is_some() { None } else { first }
    })
}

/// The tools a caller holding `scope` may use, but not plugin commands
/// ([`plugin_tool`]). Developer commands are listed only if `developer`.
#[must_use]
pub fn tools(scope: Scope, developer: bool, text: &Localiser) -> Vec<Tool> {
    GROUPS
        .iter()
        .filter_map(|group| tool(group, scope, developer, text))
        .collect()
}

fn tool(group: &Group, scope: Scope, developer: bool, text: &Localiser) -> Option<Tool> {
    let commands = group.commands(scope, developer);
    if commands.is_empty() {
        return None;
    }
    let mut description = format!("{}\n\nCommands:", group.about);
    let mut defs = Map::new();
    let mut variants = Vec::with_capacity(commands.len());
    for descriptor in &commands {
        let meta = descriptor.meta();
        let mut schema = object(descriptor.args_schema().to_value());
        let doc = english_description(schema.get("description"), meta);
        let _ = write!(description, "\n- `{}`: {doc}", meta.id);
        // Some clients refuse a `$schema` inside a tool's schema, and
        // definitions are only found at the top.
        schema.remove("$schema");
        if let Some(Value::Object(own)) = schema.remove("$defs") {
            for (name, def) in own {
                defs.entry(name).or_insert(def);
            }
        }
        // The description is in the tool's already.
        schema.remove("description");
        schema.insert("title".into(), Value::from(meta.id));
        variants.push(Value::Object(schema));
    }
    let ids: Vec<&str> = commands.iter().map(|d| d.meta().id).collect();
    let mut input = command_schema(&ids, &variants);
    if !defs.is_empty() {
        input.insert("$defs".into(), Value::Object(defs));
    }
    let title = text.text(&group.title_key());
    let read_only = commands.iter().all(|d| d.meta().kind == Kind::Query);
    let annotations = ToolAnnotations::with_title(title.clone())
        .read_only(read_only)
        .destructive(false);
    Some(
        Tool::new(group.name, description, Arc::new(input))
            .with_title(title)
            .with_annotations(annotations),
    )
}

/// `{command, params}`, with `command` one of `ids` and `params` any of
/// `variants`. There is no `anyOf` at the top: some clients refuse it.
fn command_schema(ids: &[&str], variants: &[Value]) -> JsonObject {
    object(json!({
        "type": "object",
        "required": ["command"],
        "properties": {
            "command": {
                "type": "string",
                "enum": ids,
                "description": "The command to run, by its full id.",
            },
            "params": {
                "description": "The command's arguments: the schema titled with its id. \
                                Leave it out for a command that takes none.",
                "anyOf": variants,
            },
        },
    }))
}

/// The schema's description (from the declaration's doc comment), which is
/// written for assistants, plus the scope it needs.
fn english_description(doc: Option<&Value>, meta: &Meta) -> String {
    let doc = doc.and_then(Value::as_str).unwrap_or_default();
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

fn object(value: Value) -> JsonObject {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// The plugin commands in `list` that a caller holding `scope` may run:
/// those of plugins that are on.
fn plugin_commands(
    list: &PluginList,
    scope: Scope,
) -> impl Iterator<Item = (&opal_api::PluginInfo, &opal_api::PluginCommand)> {
    list.plugins
        .iter()
        .filter(move |plugin| plugin.enabled && scope.grants(plugin.scope))
        .flat_map(|plugin| plugin.commands.iter().map(move |command| (plugin, command)))
}

/// The title of [`PLUGIN_COMMAND`].
#[must_use]
pub fn plugin_tool_title(text: &Localiser) -> String {
    text.text(&format!("mcp-tool-{}", PLUGIN_COMMAND.replace('_', "-")))
}

/// The tool, titled `title`, for the plugin commands in `list` that a
/// caller holding `scope` may run, if there are any.
#[must_use]
pub fn plugin_tool(list: &PluginList, scope: Scope, title: &str) -> Option<Tool> {
    let mut description = String::from(
        "Commands that plugins add, run by their id (plugin.list lists them).\n\nCommands:",
    );
    let mut ids = Vec::new();
    let mut variants = Vec::new();
    for (plugin, command) in plugin_commands(list, scope) {
        let doc = if command.description.is_empty() {
            &command.title
        } else {
            &command.description
        };
        let _ = write!(
            description,
            "\n- `{}`: {doc} (From the {} plugin.) Needs the `{}` scope.",
            command.id, plugin.name, plugin.scope
        );
        let mut schema = match &command.args {
            Value::Object(schema) => schema.clone(),
            _ => Map::new(),
        };
        schema.remove("$schema");
        // A plugin's own definitions can't be moved to the top without
        // clashing with another's, so references are left as they are.
        schema
            .entry("type")
            .or_insert_with(|| Value::String("object".into()));
        schema.remove("description");
        schema.insert("title".into(), Value::from(command.id.clone()));
        ids.push(command.id.as_str());
        variants.push(Value::Object(schema));
    }
    if ids.is_empty() {
        return None;
    }
    let annotations = ToolAnnotations::with_title(title)
        .read_only(false)
        .destructive(false);
    Some(
        Tool::new(
            PLUGIN_COMMAND,
            description,
            Arc::new(command_schema(&ids, &variants)),
        )
        .with_title(title)
        .with_annotations(annotations),
    )
}

/// The command name and arguments of a call. Arguments may also be given
/// beside `command` rather than in `params`.
fn parse_call(tool: &str, arguments: Option<JsonObject>) -> Result<(String, Value), ApiError> {
    let mut arguments = arguments.unwrap_or_default();
    let Some(Value::String(name)) = arguments.remove("command") else {
        return Err(ApiError::InvalidArguments {
            command: tool.to_owned(),
            problem: "`command` is missing: name one of the tool's commands".into(),
        });
    };
    let params = match arguments.remove("params") {
        Some(params) => params,
        None if arguments.is_empty() => Value::Null,
        None => Value::Object(arguments),
    };
    Ok((name, params))
}

/// The command or query a call to the tool `name` runs, and its arguments.
fn resolve(
    name: &str,
    arguments: Option<JsonObject>,
) -> Result<(&'static Descriptor, Value), ApiError> {
    let Some(group) = group(name) else {
        return Err(ApiError::UnknownCommand {
            command: name.to_owned(),
        });
    };
    let (command, params) = parse_call(name, arguments)?;
    let descriptor = descriptor_for(group, &command).ok_or(ApiError::UnknownCommand { command })?;
    Ok((descriptor, params))
}

/// Runs the tool `name` for a caller holding `scope`.
pub async fn call(
    core: &CoreHandle,
    name: &str,
    arguments: Option<JsonObject>,
    scope: Scope,
) -> CallToolResult {
    if name == PLUGIN_COMMAND {
        return envelope_result(match parse_call(name, arguments) {
            Ok((command, args)) => {
                let args = if args.is_null() { json!({}) } else { args };
                core.call(
                    "plugin.run",
                    json!({ "command": command, "args": args }),
                    scope,
                )
                .await
            }
            Err(error) => Err(error),
        });
    }
    let (descriptor, args) = match resolve(name, arguments) {
        Ok(call) => call,
        Err(error) => return envelope_result(Err(error)),
    };
    let id = descriptor.meta().id;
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
Opal Presenter shows slides to an audience. Each tool runs the commands and \
queries of one area: give `command` (its full id, such as live.next_slide) \
and `params` (its arguments). Results are envelopes: {\"status\": \"ok\", \
\"result\": ...} or {\"status\": \"error\", \"error\": {\"code\", \"details\", \
\"message\"}}. Slide indexes are zero-based. To present, on the live tool: \
live.load_slides (one string per slide, lines separated by \\n), then \
live.next_slide, live.previous_slide, live.go_to_slide, live.blank and \
live.unblank; live.state shows what is loaded and live. On the output tool, \
output.screenshot returns what the audience sees as a PNG image, and \
output.list and output.set_monitor choose the screen the output covers. \
Plugin commands run through the plugin_command tool.";

#[cfg(test)]
mod tests {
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

    fn text() -> Localiser {
        Localiser::new(
            opal_i18n::DEFAULT_LOCALE,
            &[include_str!("../../../i18n/en-AU/commands.ftl")],
        )
        .unwrap()
    }

    #[test]
    fn plugin_commands_are_one_tool_for_callers_with_their_scope() {
        let title = plugin_tool_title(&text());
        assert_eq!(title, "Plugin commands");
        let tool = plugin_tool(&list(true), Scope::Control, &title).unwrap();
        assert_eq!(tool.name, PLUGIN_COMMAND);
        assert_eq!(
            tool.input_schema["properties"]["command"]["enum"],
            json!(["org.example.stream.blank", "org.example.stream.sync"])
        );
        assert!(!tool.input_schema.contains_key("anyOf"));
        assert!(plugin_tool(&list(true), Scope::Read, &title).is_none());
        assert!(plugin_tool(&list(false), Scope::Edit, &title).is_none());
    }

    #[test]
    fn calls_name_a_command_in_full_or_by_the_tools_own_name() {
        let call = |tool: &str, args: Value| {
            resolve(tool, Some(object(args))).map(|(d, params)| (d.meta().id, params))
        };
        assert_eq!(
            call(
                "live",
                json!({ "command": "live.go_to_slide", "params": { "index": 2 } })
            )
            .unwrap(),
            ("live.go_to_slide", json!({ "index": 2 }))
        );
        assert_eq!(
            call("live", json!({ "command": "go_to_slide", "index": 2 })).unwrap(),
            ("live.go_to_slide", json!({ "index": 2 }))
        );
        // A short name may come from any of the tool's areas.
        assert_eq!(
            call("app", json!({ "command": "undo" })).unwrap(),
            ("edit.undo", Value::Null)
        );
        // Any tool runs any command named in full.
        assert_eq!(
            call("live", json!({ "command": "service.state" })).unwrap(),
            ("service.state", Value::Null)
        );
        assert!(matches!(
            resolve("live", None),
            Err(ApiError::InvalidArguments { .. })
        ));
        assert!(matches!(
            call("live", json!({ "command": "nothing" })),
            Err(ApiError::UnknownCommand { .. })
        ));
        assert!(matches!(
            call("live_next_slide", json!({ "command": "live.next_slide" })),
            Err(ApiError::UnknownCommand { .. })
        ));
    }
}
