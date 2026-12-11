# The manifest

Every plugin has `manifest.json` at the top of its `.opalplugin` file. Opal
reads it before anything else: to show the install dialog, and to add the
plugin's commands, menus, layouts and settings without running any code.

Opal keeps fields it doesn't know and ignores them, so a manifest written
for a newer Opal still loads with what this one understands.

## Fields

```json
{
  "format": "opal.plugin",
  "formatVersion": 1,
  "id": "org.example.planning-centre",
  "version": "1.2.0",
  "name": "@name",
  "description": "@description",
  "author": { "name": "Example Church", "url": "https://example.org" },
  "website": "https://example.org/opal",
  "licence": "MIT",
  "icon": "icons/plan.svg",
  "opal": ">=0.2, <2",
  "permissions": {
    "commands": "control",
    "network": ["api.planningcenteronline.com"]
  },
  "updates": "https://example.org/opal/planning-centre.json",
  "contributes": {}
}
```

| Field | Required | What it holds |
|---|---|---|
| `format` | Yes | Always `opal.plugin`. |
| `formatVersion` | Yes | `1`. Opal refuses a version it doesn't read. |
| `id` | Yes | Reverse-DNS: two or more parts of lowercase letters, digits, `-` and `_`, separated by dots, such as `org.example.planning-centre`. At most 128 characters. **Never change it**: settings, shortcuts and updates follow it. |
| `version` | Yes | The plugin's version, such as `1.2.0`. Raise it for every release: updates are offered only for a higher version. |
| `name` | Yes | Its name, or `@key` for a string in its Fluent files. |
| `description` | No | What it does, in one sentence, or `@key`. |
| `author` | No | `name`, and optionally `url`. A signed plugin shows this name beside its key. |
| `website` | No | Its web page. Settings links to it. Must be `https://`. |
| `licence` | No | An SPDX expression, such as `MIT` or `MIT OR Apache-2.0`. |
| `icon` | No | An SVG in the package, such as `icons/plan.svg`. Draw it in one colour: Opal tints it to match the interface. |
| `opal` | No | The Opal versions it works with, such as `>=0.2, <2`. Outside the range, Opal says which version the plugin needs and doesn't add it. Leave it out only if the plugin works with any Opal. |
| `permissions` | No | What it may do. See below. Nothing that isn't listed is granted. |
| `updates` | No | An HTTPS address of its updates file. See [Updates](publishing.md#updates). |
| `contributes` | No | What it adds to Opal. See below. |

## Permissions

```json
"permissions": {
  "commands": "control",
  "network": ["api.example.org"]
}
```

| Field | What it allows | Shown on install as |
|---|---|---|
| `commands` | The most powerful Opal commands it may run: `read` (the default), `control` or `edit`. Each includes the one before. | “See slides, services and the library”, “Control slides and services” or “Change songs, services and the library” |
| `network` | Host names its code may reach, over HTTPS only. List each host in full: `api.example.org`, not `example.org`. | “Connect to api.example.org” |

| Scope | Lets the plugin |
|---|---|
| `read` | Look at state, outputs and the library without changing anything. |
| `control` | Also run the live output: move between slides, blank and unblank, show alerts. |
| `edit` | Also change the library and services. |

Every command a plugin adds runs with this scope, however it is started.
No plugin can run `plugin.*` commands. An update that asks for more is
shown with what is new before it is installed.

## Strings

Any `name`, `description` or `title` can be a Fluent key with an `@` in
front, such as `"@stand-by"`. Opal looks it up in the plugin's own
`i18n/<locale>/*.ftl` files, in the person's language, then in `i18n/en-AU`,
and shows the key itself if neither has it.

```
i18n/en-AU/stand-by.ftl
```

```ftl
name = Stand by
description = Blanks the screen and shows a message during a break.
stand-by = Stand by
message = Message
```

Write strings in sentence case. Opal's own strings use Australian English;
use what suits your plugin, and add a folder for each language you have.

## Contributions

Each kind of contribution is a list (or, for settings, an object) under
`contributes`. Opal ignores kinds it doesn't know.

Every id a plugin contributes starts with the plugin's id and a dot:
`org.example.stand-by.start`.

### commands

```json
{
  "id": "org.example.stand-by.start",
  "title": "@stand-by",
  "description": "@stand-by-description",
  "icon": "icons/pause.svg",
  "shortcut": "Ctrl+Alt+B",
  "args": {
    "type": "object",
    "properties": { "seconds": { "type": "integer", "minimum": 1 } }
  },
  "run": [
    { "command": "live.blank", "args": { "mode": "{{settings.blank-to}}" } },
    { "command": "live.show_alert", "args": { "text": "Back in {{args.seconds}} seconds" } }
  ]
}
```

| Field | Required | What it holds |
|---|---|---|
| `id` | Yes | Under the plugin's id. Each command once. |
| `title` | Yes | What the search and menus show, or `@key`. |
| `description` | No | A line about what it does, or `@key`. |
| `icon` | No | An SVG in the package. |
| `shortcut` | No | A default shortcut, such as `Ctrl+Alt+B`. People can change it in Settings › Shortcuts. On a Mac, `Ctrl` is ⌘. |
| `args` | No | Its arguments, as a JSON Schema object. MCP clients and code see them. |
| `run` | No | Opal commands to run, in order. Leave it out and the plugin's code handles the command. |

Each step in `run` names an Opal `command` and its `args`. The steps run in
order and stop at the first that fails, and Opal shows what went wrong.

In a step's arguments, `{{args.name}}` is the command's argument `name` and
`{{settings.name}}` is the plugin's setting `name`:

- A string that is only a placeholder, such as `"{{settings.seconds}}"`,
  becomes the value itself, keeping its type: a number stays a number. A
  value that isn't there becomes `null`.
- A placeholder inside other text, such as `"Back in {{args.seconds}}
  seconds"`, is written into the text. A value that isn't there is left
  out.

### menus

```json
{ "place": "tools", "command": "org.example.stand-by.start", "title": "@menu-title" }
```

| Field | Required | What it holds |
|---|---|---|
| `command` | Yes | One of the plugin's own commands. |
| `place` | Yes | `tools`, `file.import`, `file.export` or `view`. |
| `title` | No | The entry's words, or `@key`. Without it, the command's title. |

| Place | Where the entry goes |
|---|---|
| `tools` | Tools. A plugin with one entry gets it in Tools itself; with several, a submenu with the plugin's name. When many plugins have several entries, they are listed as “Plugin › Title”. |
| `file.import` | The end of File › Import. |
| `file.export` | The end of File › Export. |
| `view` | The end of View. |

An entry in a place this Opal doesn't know isn't shown.

### presets

A layout of the operator window, listed in View › Layout below Opal's own.

```json
{
  "id": "org.example.stand-by.stream-desk",
  "name": "@stream-desk",
  "tree": {
    "root": {
      "kind": "split",
      "axis": "horizontal",
      "weights": [0.3, 0.7],
      "children": [
        { "kind": "tabs", "panels": ["service", "songs", "media"] },
        { "kind": "tabs", "panels": ["live", "preview"] }
      ]
    }
  }
}
```

`tree` takes the form `layout.restore` takes: splits (`horizontal` or
`vertical`, with a weight for each child) and groups of tabs, made of
Opal's panels. `layout.state` answers the current layout in the same form,
so arrange the window, then copy what `layout.state` returns.

### settings

The plugin's settings, as a JSON Schema object. Opal draws them as a page
under Settings › Integrations, keeps them with the person's other settings,
and passes them to `{{settings.name}}` and to code.

```json
"settings": {
  "type": "object",
  "order": ["blank-to", "message", "seconds"],
  "properties": {
    "blank-to": {
      "type": "string",
      "title": "@blank-to",
      "enum": ["black", "logo"],
      "enumTitles": ["@blank-black", "@blank-logo"],
      "default": "black"
    },
    "message": {
      "type": "string",
      "title": "@message",
      "description": "@message-description",
      "default": "We’ll be right back"
    },
    "seconds": { "type": "integer", "title": "@seconds", "minimum": 1, "maximum": 600, "default": 30 },
    "show-alert": { "type": "boolean", "title": "@show-alert", "default": true }
  }
}
```

| Type | Drawn as |
|---|---|
| `boolean` | A switch |
| `string` | A text box |
| `string` with `enum` | A choice; `enumTitles` gives each value's words |
| `integer` or `number` | A number box, kept between `minimum` and `maximum` |

Each setting may have `title`, `description` and `default`. `order` lists
the settings in the order the page shows them; any it leaves out follow,
by title. Other types are skipped, with a note in the plugin's log. Give
every setting a `default`.

Settings travel when people export their settings to another computer.
Whether the plugin is on or off stays with each computer.

### events

The events the plugin's code wants, by their API names:

```json
"events": ["live_slide_changed", "service_changed"]
```

Only plugins with code get events. The full list is under `event` in
[`opal-api.json`](../../crates/opal-api/schema/opal-api.json). See
[Events](code.md#events).

## What Opal checks

Opal refuses a manifest, and says why, when:

- `format`, `formatVersion`, `id`, `version` or `name` is missing or wrong;
- a command or layout id isn't under the plugin's id, or a command is
  listed twice or has no title;
- a step runs a `plugin.*` command;
- a menu entry names a command the plugin doesn't add;
- `opal` isn't a version range, or doesn't include this Opal.
