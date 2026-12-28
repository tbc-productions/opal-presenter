//! The command palette's logic, kept apart from Slint so it can be tested:
//! the list of commands, matching, and how to ask for each detail a command
//! needs.
//!
//! The palette is generated from the registry, so it can run every command
//! and query: a menu or button that lacks a detail opens it to ask. Its
//! list offers only what an operator would look for there ([`COMMANDS`]),
//! some of it through the dialog that leads to it ([`OPENS`]). [`binding`] says how the palette asks for a
//! command's details; the coverage test uses it to fail the build when a
//! command has a detail the palette cannot ask for, or no text to show.

use opal_api::{Descriptor, Kind, Meta, registry};
use opal_i18n::Localiser;
use serde_json::{Map, Value, json};

use crate::shortcuts;
use crate::text;

/// One command or query in the palette.
#[derive(Debug, Clone)]
pub struct Entry {
    /// What it runs.
    pub descriptor: &'static Descriptor,
    /// Its title.
    pub title: String,
    /// Its help text.
    pub description: String,
    /// Its default shortcuts, the platform's way.
    pub shortcut: String,
    /// How to ask for the details it needs, in order.
    pub prompts: Vec<Prompt>,
    /// The menu entry that runs it instead, from a dialog or file picker.
    pub opens: Option<&'static str>,
    /// Whether the palette lists it (see [`COMMANDS`]).
    pub listed: bool,
    /// The plugin command it runs (through `plugin.run`, its descriptor),
    /// for a plugin's entry.
    pub plugin: Option<String>,
}

/// The commands the palette lists: what an operator would look for there.
/// It runs every other command too, when a menu or button lacks a detail,
/// but leaves them out of its list: they need a detail nobody types (an
/// id, a path, JSON, a divider's position), are reached from their panel
/// or dialog, or read state as data for automation. The search itself
/// finds library items and Bible passages to add, preview and show.
pub const COMMANDS: &[&str] = &[
    // Live.
    "live.next_slide",
    "live.previous_slide",
    "live.go_to_slide",
    "live.go_to_section",
    "live.next_item",
    "live.previous_item",
    "live.unblank",
    "live.blank_to_black",
    "live.blank_to_background",
    "live.blank_to_logo",
    "live.blank_to_desktop",
    "live.clear",
    "live.set_display_output",
    "live.show_alert",
    "live.hide_alert",
    "live.control_media",
    "preview.go_live",
    "obs.switch_scene",
    // The service.
    "service.new",
    "service.open",
    "service.save",
    "service.save_as",
    "service.print_order",
    "service.export_order",
    "service.export_slides",
    // The library and Bibles.
    "library.open",
    "library.create",
    "library.import",
    "library.import_pack",
    "library.add_song",
    "library.new_theme",
    "library.add_starter_themes",
    "library.add_starter_styles",
    "library.add_web_page",
    "library.add_live_feed",
    "library.find_duplicates",
    "library.song_list_report",
    "library.rescan",
    "bible.list",
    "bible.import",
    "bible.download",
    "bible.remove",
    "ccli.set_tracking",
    "ccli.export_usage",
    // Editing.
    "edit.undo",
    "edit.redo",
    // Panels and screens.
    "layout.show_panel",
    "layout.apply_preset",
    "layout.reset",
    "output.set_monitor",
    "output.identify",
    "output.set_keep_pointer_off",
    // Settings.
    "settings.set_remote_control",
    "settings.set_obs_enabled",
    "settings.set_general",
    "settings.set_shortcuts",
    "settings.set_language_model",
    "settings.export",
    "settings.import",
    // Help.
    "app.open_user_guide",
    "app.check_for_updates",
    // Plugins: the updates check, and, in developer mode, making them.
    "plugin.check_updates",
    "plugin.new",
    "plugin.load_folder",
    "plugin.validate",
    "plugin.pack",
    "plugin.log",
];

/// Commands the palette offers through the menu entry that leads to them,
/// as `(command, menu entry)`: a file picker rather than a typed path, or
/// the dialog where it's set.
pub const OPENS: &[(&str, &str)] = &[
    ("service.open", "service.open"),
    ("service.save", "service.save"),
    ("service.save_as", "service.save-as"),
    ("service.print_order", "service.print"),
    ("service.export_order", "service.print"),
    ("service.export_slides", "service.export-slides"),
    ("library.open", "library.open"),
    ("library.create", "library.create"),
    ("library.import", "import.files"),
    ("library.import_pack", "import.pack"),
    ("library.add_song", "import.song"),
    ("settings.set_language_model", "app.settings"),
    ("library.song_list_report", "library.song-list"),
    ("library.find_duplicates", "library.tidy"),
    ("library.rescan", "library.rescan"),
    ("bible.import", "import.bible"),
    ("bible.download", "import.get-bible"),
    ("bible.list", "bible.manage"),
    ("bible.remove", "bible.manage"),
    ("ccli.export_usage", "library.ccli"),
    ("settings.export", "settings.export"),
    ("settings.import", "settings.import"),
    ("settings.set_general", "app.settings"),
    ("settings.set_shortcuts", "app.shortcuts"),
    ("app.check_for_updates", "app.check-updates"),
];

/// Every command and query, in registry order, listed or not.
///
/// # Panics
///
/// If a command has a detail the palette cannot ask for; the coverage test
/// rules that out.
#[must_use]
pub fn entries(text: &Localiser) -> Vec<Entry> {
    registry()
        .iter()
        .map(|descriptor| {
            let meta = descriptor.meta();
            Entry {
                descriptor,
                title: text::title(text, meta),
                description: text::description(text, meta),
                shortcut: shortcuts::display_all(text, meta.shortcuts),
                prompts: binding(descriptor).unwrap_or_else(|problem| panic!("{problem}")),
                opens: OPENS
                    .iter()
                    .find(|(id, _)| *id == meta.id)
                    .map(|(_, menu)| *menu),
                listed: COMMANDS.contains(&meta.id),
                plugin: None,
            }
        })
        .collect()
}

/// Where the choices for a detail come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choices {
    /// The panels of the operator window (`layout.state`).
    Panels,
    /// The loaded slides (`live.state`).
    Slides,
    /// "In a window" and the connected monitors (`output.list`).
    Screens,
    /// The four edges of the window, for moving a panel.
    WindowEdges,
    /// The values the schema lists.
    Listed,
    /// Yes or no, for an on/off detail.
    YesNo,
    /// The alerts saved on this computer (`alerts.list`).
    SavedAlerts,
    /// A new alert, then the saved ones.
    NewOrSavedAlert,
    /// Opal's panel presets, then the operator's own.
    LayoutPresets,
    /// The operator's own panel presets.
    OwnLayoutPresets,
}

/// How to ask for one detail.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Choose from a list.
    Choose(Choices, Vec<String>),
    /// Type a whole number, at least this.
    WholeNumber(i64),
    /// Type a number.
    Number,
    /// Type some text.
    Text,
    /// Type several pieces of text, separated by `|`.
    TextList,
    /// Paste JSON.
    Json,
}

/// One detail a command needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    /// The argument's name, such as `index`.
    pub field: String,
    /// How to ask for it.
    pub ask: Ask,
}

impl Prompt {
    /// The Fluent message naming this detail, such as `palette-arg-index`.
    #[must_use]
    pub fn label_id(&self) -> String {
        format!("palette-arg-{}", self.field.replace('_', "-"))
    }
}

/// Details whose choices come from the app's state rather than the schema.
const CHOSEN: &[(&str, &str, Choices)] = &[
    ("layout.show_panel", "panel", Choices::Panels),
    ("layout.close_panel", "panel", Choices::Panels),
    ("layout.move_panel", "panel", Choices::Panels),
    ("layout.move_panel", "target", Choices::WindowEdges),
    ("live.go_to_slide", "index", Choices::Slides),
    ("output.set_monitor", "monitor", Choices::Screens),
    ("alerts.delete", "alert", Choices::SavedAlerts),
    ("alerts.save", "alert", Choices::NewOrSavedAlert),
    ("layout.apply_preset", "preset", Choices::LayoutPresets),
    ("layout.rename_preset", "preset", Choices::OwnLayoutPresets),
    ("layout.delete_preset", "preset", Choices::OwnLayoutPresets),
];

/// How the palette offers `descriptor`: the details it asks for, in order.
/// Only required arguments are asked for; the rest take their defaults.
///
/// This is the palette's half of the "every command has a UI binding"
/// rule: it fails for a command with a required argument the palette has
/// no way to ask for.
pub fn binding(descriptor: &Descriptor) -> Result<Vec<Prompt>, String> {
    let meta = descriptor.meta();
    let schema = descriptor.args_schema().to_value();
    let defs = schema.get("$defs").cloned().unwrap_or(Value::Null);
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |fields| {
            fields.iter().filter_map(Value::as_str).collect()
        });

    // Commands offered through a menu entry ask for nothing here: the
    // window or dialog the entry opens does.
    if OPENS.iter().any(|(id, _)| *id == meta.id) {
        return Ok(Vec::new());
    }
    let mut prompts = Vec::new();
    for field in required {
        let property = properties
            .get(field)
            .ok_or_else(|| format!("`{}` requires `{field}` but does not describe it", meta.id))?;
        let ask = if let Some((_, _, choices)) = CHOSEN
            .iter()
            .find(|(id, name, _)| *id == meta.id && *name == field)
        {
            Ask::Choose(*choices, Vec::new())
        } else {
            ask_for(&resolve(property, &defs)).ok_or_else(|| {
                format!(
                    "the palette cannot ask for `{field}` of `{}`; add a way to choose it to \
                     `CHOSEN` in crates/opal-ui/src/palette.rs",
                    meta.id
                )
            })?
        };
        prompts.push(Prompt {
            field: field.to_owned(),
            ask,
        });
    }
    Ok(prompts)
}

/// Follows a `$ref` into `$defs`.
fn resolve(schema: &Value, defs: &Value) -> Value {
    let Some(reference) = schema.get("$ref").and_then(Value::as_str) else {
        return schema.clone();
    };
    reference
        .strip_prefix("#/$defs/")
        .and_then(|name| defs.get(name))
        .map_or_else(|| schema.clone(), |target| resolve(target, defs))
}

fn ask_for(schema: &Value) -> Option<Ask> {
    // Any JSON at all, such as a saved layout.
    if schema.as_bool() == Some(true)
        || schema
            .as_object()
            .is_some_and(|object| object.keys().all(|key| key == "description"))
    {
        return Some(Ask::Json);
    }
    let types: Vec<&str> = match schema.get("type") {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let listed: Option<Vec<String>> = schema.get("enum").and_then(Value::as_array).map(|values| {
        values
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    });
    // An enum whose values are documented one by one: `oneOf` of `const`s.
    let listed = listed.or_else(|| {
        let options = schema.get("oneOf")?.as_array()?;
        options
            .iter()
            .map(|option| option.get("const")?.as_str().map(str::to_owned))
            .collect()
    });
    if let Some(values) = listed.filter(|values| !values.is_empty()) {
        return Some(Ask::Choose(Choices::Listed, values));
    }
    if types.contains(&"boolean") {
        return Some(Ask::Choose(Choices::YesNo, Vec::new()));
    }
    if types.contains(&"integer") {
        return Some(Ask::WholeNumber(
            schema
                .get("minimum")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MIN),
        ));
    }
    if types.contains(&"number") {
        return Some(Ask::Number);
    }
    if types.contains(&"string") {
        return Some(Ask::Text);
    }
    if types.contains(&"array")
        && schema.pointer("/items/type").and_then(Value::as_str) == Some("string")
    {
        return Some(Ask::TextList);
    }
    None
}

/// The hint shown while asking, if the kind of answer needs one.
#[must_use]
pub fn hint_id(ask: &Ask) -> Option<&'static str> {
    Some(match ask {
        Ask::Choose(..) => "palette-hint-choose",
        Ask::WholeNumber(_) => "palette-hint-whole-number",
        Ask::Number => "palette-hint-number",
        Ask::Text => return None,
        Ask::TextList => "palette-hint-text-list",
        Ask::Json => "palette-hint-json",
    })
}

/// Turns typed text into an argument value, or the Fluent id of what is
/// wrong with it.
pub fn parse_typed(ask: &Ask, typed: &str) -> Result<Value, &'static str> {
    let typed = typed.trim();
    match ask {
        Ask::Choose(..) => Err("palette-no-choices"),
        Ask::WholeNumber(minimum) => typed
            .parse::<i64>()
            .ok()
            .filter(|n| n >= minimum)
            .map(Value::from)
            .ok_or("palette-error-whole-number"),
        Ask::Number => typed
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map(Value::from)
            .ok_or("palette-error-number"),
        Ask::Text if typed.is_empty() => Err("palette-error-empty"),
        Ask::Text => Ok(Value::from(typed)),
        Ask::TextList => {
            let items: Vec<Value> = typed
                .split('|')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(Value::from)
                .collect();
            if items.is_empty() {
                Err("palette-error-empty")
            } else {
                Ok(Value::Array(items))
            }
        }
        Ask::Json => serde_json::from_str(typed).map_err(|_| "palette-error-json"),
    }
}

/// The window edges a panel can be moved to, as `(Fluent id, target)`.
#[must_use]
pub fn window_edges() -> Vec<(&'static str, Value)> {
    ["left", "right", "top", "bottom"]
        .into_iter()
        .map(|edge| {
            let id = match edge {
                "left" => "palette-choice-window-edge-left",
                "right" => "palette-choice-window-edge-right",
                "top" => "palette-choice-window-edge-top",
                _ => "palette-choice-window-edge-bottom",
            };
            (id, json!({ "kind": "window", "edge": edge }))
        })
        .collect()
}

/// Collects answers into the arguments object.
#[must_use]
pub fn arguments(answers: Vec<(String, Value)>) -> Value {
    Value::Object(answers.into_iter().collect::<Map<String, Value>>())
}

/// How well `query` matches `candidate`, or `None` if it does not: every
/// character of the query must appear in order. Matches at the start of
/// words and runs of matching characters score higher.
#[must_use]
pub fn score(query: &str, candidate: &str) -> Option<i32> {
    let query: Vec<char> = query
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if query.is_empty() {
        return Some(0);
    }
    let candidate: Vec<char> = candidate.to_lowercase().chars().collect();
    let mut score = 0;
    let mut next = 0;
    let mut previous_match: Option<usize> = None;
    for (index, &c) in candidate.iter().enumerate() {
        if next < query.len() && c == query[next] {
            let word_start = index == 0 || !candidate[index - 1].is_alphanumeric();
            score += 1;
            if word_start {
                score += 8;
            }
            if previous_match.is_some_and(|previous| previous + 1 == index) {
                score += 4;
            }
            if index == 0 {
                score += 4;
            }
            previous_match = Some(index);
            next += 1;
        }
    }
    if next < query.len() {
        return None;
    }
    // Prefer shorter candidates when the match is otherwise as good.
    Some(score * 16 - i32::try_from(candidate.len()).unwrap_or(i32::MAX).min(15))
}

/// The positions in `items` that match `query`, best first. Each item is
/// matched on its title first, then on its other text with a lower score.
#[must_use]
pub fn filter<'a>(query: &str, items: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<usize> {
    let mut scored: Vec<(usize, i32)> = items
        .enumerate()
        .filter_map(|(index, (title, other))| {
            let best = score(query, title)
                .map(|s| s + 1000)
                .or_else(|| score(query, other));
            best.map(|s| (index, s))
        })
        .collect();
    // Stable: equal scores keep registry order.
    scored.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(index, _)| index).collect()
}

/// How a listed command matches what was typed: by its title, or only by
/// its other text (its id and description).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Matched {
    /// Every typed word starts a word of the title.
    Title,
    /// Every typed word starts a word of the title or the other text.
    Other,
}

/// The lowercase words of `text`.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// How `title` and `other` match `query`, or `None` when some typed word
/// starts none of their words. Nothing typed matches everything.
#[must_use]
pub fn matched(query: &str, title: &str, other: &str) -> Option<Matched> {
    let typed = words(query);
    let found = |among: &[String]| {
        typed.iter().all(|word| {
            among
                .iter()
                .any(|candidate| candidate.starts_with(word.as_str()))
        })
    };
    let mut among = words(title);
    if found(&among) {
        return Some(Matched::Title);
    }
    among.extend(words(other));
    found(&among).then_some(Matched::Other)
}

/// The positions in `items` (title, other text) that match `query`: those
/// matched by title first, then the rest, each in alphabetical order.
#[must_use]
pub fn find<'a>(query: &str, items: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<usize> {
    let mut found: Vec<(Matched, String, usize)> = items
        .enumerate()
        .filter_map(|(index, (title, other))| {
            matched(query, title, other).map(|how| (how, title.to_lowercase(), index))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(.., index)| index).collect()
}

/// The secondary text an entry is matched on: its id and description, so
/// `next_slide` and words from the help text find it too.
#[must_use]
pub fn search_text(meta: &Meta, description: &str) -> String {
    format!("{} {description}", meta.id)
}

/// Whether running an entry reads something to show (a query) rather than
/// changing something.
#[must_use]
pub fn shows_result(entry: &Entry) -> bool {
    entry.descriptor.meta().kind == Kind::Query
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_matching_prefers_word_starts() {
        assert!(score("ns", "Next slide").is_some());
        assert!(score("xyz", "Next slide").is_none());
        let next = score("next", "Next slide").unwrap();
        let unrelated = score("next", "Panel layout state next").unwrap();
        assert!(next > unrelated);
        let titles = [("Previous slide", ""), ("Next slide", ""), ("Blank", "")];
        let order = filter("sl", titles.iter().map(|(a, b)| (*a, *b)));
        assert_eq!(order.len(), 2);
        assert_eq!(filter("", titles.iter().map(|(a, b)| (*a, *b))), [0, 1, 2]);
    }

    #[test]
    fn commands_match_word_starts_and_sort_by_title() {
        let items = [
            ("Next slide", "live.next_slide show the next slide"),
            ("Blank to black", "live.blank_to_black hide the slide"),
            ("Go to slide", "live.go_to_slide choose a slide"),
            ("Download a Bible", "bible.download a freely licensed Bible"),
        ];
        let found = |query| find(query, items.iter().map(|(a, b)| (*a, *b)));
        // Titles first, then other text, each alphabetically.
        assert_eq!(found("slide"), [2, 0, 1]);
        assert_eq!(found("sli ne"), [0]);
        // Letters scattered through the text don't match.
        assert_eq!(found("by faith"), [0_usize; 0]);
        assert_eq!(found(""), [1, 3, 2, 0]);
    }

    #[test]
    fn listed_commands_exist_and_dialogs_open_from_the_list() {
        for id in COMMANDS {
            assert!(registry().get(id).is_some(), "no command `{id}`");
        }
        for (id, _) in OPENS {
            assert!(
                COMMANDS.contains(id),
                "`{id}` opens a dialog but isn’t listed"
            );
        }
    }

    #[test]
    fn descriptions_are_searched_too() {
        let items = [("Blank", "hide the slide"), ("Unblank", "show it again")];
        assert_eq!(filter("hide", items.iter().map(|(a, b)| (*a, *b))), [0]);
    }

    #[test]
    fn asks_for_required_details_only() {
        let go_to = registry().get("live.go_to_slide").unwrap();
        assert_eq!(
            binding(go_to).unwrap(),
            [Prompt {
                field: "index".into(),
                ask: Ask::Choose(Choices::Slides, Vec::new())
            }]
        );
        // `mode` has a default, so blanking asks nothing.
        let blank = binding(registry().get("live.blank").unwrap()).unwrap();
        assert_eq!(blank.len(), 0);
        let load = registry().get("live.load_slides").unwrap();
        assert_eq!(binding(load).unwrap()[0].ask, Ask::TextList);
        let resize = registry().get("layout.resize_split").unwrap();
        let asks: Vec<_> = binding(resize)
            .unwrap()
            .into_iter()
            .map(|p| p.ask)
            .collect();
        assert_eq!(
            asks,
            [Ask::WholeNumber(0), Ask::WholeNumber(0), Ask::Number]
        );
        let restore = registry().get("layout.restore").unwrap();
        assert_eq!(binding(restore).unwrap()[0].ask, Ask::Json);
    }

    #[test]
    fn parses_typed_answers() {
        assert_eq!(parse_typed(&Ask::WholeNumber(0), " 3 "), Ok(json!(3)));
        assert_eq!(
            parse_typed(&Ask::WholeNumber(0), "-1"),
            Err("palette-error-whole-number")
        );
        assert_eq!(parse_typed(&Ask::Number, "0.25"), Ok(json!(0.25)));
        assert_eq!(
            parse_typed(&Ask::TextList, "One | Two |"),
            Ok(json!(["One", "Two"]))
        );
        assert_eq!(parse_typed(&Ask::Text, "  "), Err("palette-error-empty"));
        assert_eq!(parse_typed(&Ask::Json, "{"), Err("palette-error-json"));
    }
}
