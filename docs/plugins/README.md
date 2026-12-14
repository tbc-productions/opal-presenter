# Making plugins

A plugin adds to Opal Presenter: commands, menu entries, layouts, a
settings page and, with code, anything Opal's commands can do. It never
changes or hides what Opal already has.

A plugin is one file, `name.opalplugin`, that people add from
**Settings › Integrations › Add plugin…**. Opal shows what it may do
before adding it.

| Page | What it covers |
|---|---|
| This page | What a plugin can do, and a first plugin in five minutes |
| [The manifest](manifest.md) | Every field of `manifest.json` |
| [Plugin code](code.md) | Code in Rust (or any language that builds WebAssembly components), what it may call, and its limits |
| [Packing, signing and updates](publishing.md) | Making the `.opalplugin` file, signing it, offering updates, and a checklist before you share it |

## What a plugin can do

| | Without code | With code |
|---|---|---|
| Commands in the search, on shortcuts and over MCP | Yes: each runs a list of Opal commands | Yes: your code decides what happens |
| Menu entries in Tools, File › Import, File › Export and View | Yes | Yes |
| Layouts in View › Layout | Yes | Yes |
| A settings page under Settings › Integrations | Yes | Yes |
| Keep its own data between runs | No | Yes |
| Reach a web service | No | Yes, hosts it lists, over HTTPS |
| Respond to events, such as a new live slide | No | Yes |

Panels, status bar items, right-click menu entries, new kinds of library
item, importers and exporters come in later versions of the plugin
interface. A plugin written now keeps working when they arrive.

## Two kinds of plugin

**Plugins without code** are a `manifest.json`, and usually a strings file.
Each command lists Opal commands to run in order, with values from the
command's arguments and the plugin's settings filled in.

**Plugins with code** add `plugin.wasm`, a WebAssembly component. Its code
runs in a sandbox, on its own thread, and acts on Opal only through Opal's
commands, as an MCP client does. It can't see files, the network or other
plugins unless its manifest asks and the person adding it agrees.

## A first plugin

This plugin adds **Tools › Stand by**: it blanks the live output to black
and shows “We’ll be right back”.

1. Make a folder with a file named `manifest.json`:

   ```json
   {
     "format": "opal.plugin",
     "formatVersion": 1,
     "id": "org.example.stand-by",
     "version": "1.0.0",
     "name": "Stand by",
     "description": "Blanks the screen and shows a message during a break.",
     "author": { "name": "Example Church" },
     "licence": "MIT",
     "opal": ">=0.1, <2",
     "permissions": { "commands": "control" },
     "contributes": {
       "commands": [
         {
           "id": "org.example.stand-by.start",
           "title": "Stand by",
           "run": [
             { "command": "live.blank", "args": { "mode": "black" } },
             { "command": "live.show_alert", "args": { "text": "We’ll be right back" } }
           ]
         }
       ],
       "menus": [{ "place": "tools", "command": "org.example.stand-by.start" }]
     }
   }
   ```

2. Zip the folder's contents, so `manifest.json` is at the top of the zip,
   and rename the zip to `stand-by.opalplugin`:

   ```bash
   cd stand-by && zip -r ../stand-by.opalplugin .
   ```

3. In Opal, choose **Settings › Integrations › Add plugin…** and pick the
   file. Opal shows its name, version, author and “Control slides and
   services”. Choose **Add**.

**Tools › Stand by** is now in the menu bar, the command is in the search,
it can have a shortcut, and an assistant connected over MCP can run it.

Two complete examples are in the repository:

- [`examples/plugins/stream-tools`](../../examples/plugins/stream-tools):
  no code. Commands in every menu place, a shortcut, a layout, settings
  of every type, and translated strings.
- [`examples/plugins/service-notes`](../../examples/plugins/service-notes):
  Rust code. A query, a message in the window, kept state, an event, and a
  web request to a listed host.

## Finding Opal's commands

A plugin uses the same commands as the interface, MCP and shortcuts. Each
has an id such as `live.next_slide`, arguments, and a scope: **read**
(look), **control** (run the live output) or **edit** (change the library
and services).

- [`crates/opal-api/schema/opal-api.json`](../../crates/opal-api/schema/opal-api.json)
  lists every command and query under `entries`, with its arguments as
  JSON Schema, what it answers and its scope. Every event is under `event`.
- An assistant connected over MCP sees the same list, grouped by area into
  tools (`live`, `service` and so on). Plugin commands run through the
  `plugin_command` tool.

## Good plugins

- **Ask for the least.** Use the smallest scope that works, and list only
  the hosts you need. People see both before they add the plugin.
- **Write like Opal.** Sentence case for every title (“Stand by”, not
  “Stand By”), short labels, and messages that say what to do next. See
  [Opal's writing guide](../design/writing.md).
- **Translate.** Put words in `i18n/<locale>/*.ftl` and refer to them as
  `@key`. Opal shows the person's language when you have it, and English
  otherwise.
- **Keep your id.** People's settings, shortcuts and updates follow it.
  Change the version, never the id.
