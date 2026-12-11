# Plugin code

When a list of Opal commands isn't enough, a plugin brings code:
`plugin.wasm`, a WebAssembly component. Opal runs it in a sandbox, and it
acts on Opal only through Opal's commands, within the permissions in its
manifest.

A command in the manifest without `run` is handled by the code. Everything
else the manifest declares (menus, layouts, settings) works as it does
without code.

## In Rust

The `opal-plugin` crate is the SDK. It is MIT or Apache-2.0, so your plugin
may use any licence.

### Set up

Add the WebAssembly target once:

```bash
rustup target add wasm32-wasip2
```

Make a library crate:

```toml
[package]
name = "stand-by"
version = "1.0.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
opal-plugin = { git = "https://github.com/tbc-productions/opal-presenter" }
```

Pin the dependency to a release tag (`tag = "v1.0.0"`) so a later Opal
doesn't change your build.

### Write it

Implement `Plugin` and name the type with `plugin!`:

```rust
use opal_plugin::{Level, Value, json};

struct StandBy;

const START: &str = "org.example.stand-by.start";

impl opal_plugin::Plugin for StandBy {
    fn init() -> Result<(), String> {
        opal_plugin::log(Level::Info, "started");
        Ok(())
    }

    fn run_command(command: &str, args: Value) -> Result<(), String> {
        match command {
            START => {
                let settings = opal_plugin::settings();
                opal_plugin::run("live.blank", &json!({ "mode": "black" }))?;
                opal_plugin::run(
                    "live.show_alert",
                    &json!({ "text": settings["message"], "seconds": args["seconds"] }),
                )?;
                Ok(())
            }
            other => Err(format!("Stand by has no command {other}.")),
        }
    }

    fn on_event(name: &str, _event: Value) {
        if name == "live_slide_changed" {
            let shown = opal_plugin::state("shown").and_then(|n| n.as_u64()).unwrap_or(0);
            opal_plugin::set_state("shown", Some(&json!(shown + 1)));
        }
    }
}

opal_plugin::plugin!(StandBy);
```

`init` and `on_event` are optional. An error from `init` stops the plugin
starting; an error from `run_command` is shown to the person who ran the
command, so write it for them.

### Build it

`cargo opal-plugin` makes, builds, packs and signs plugins. Install it
once, with the WebAssembly target:

```bash
cargo install --git https://github.com/tbc-productions/opal-presenter cargo-opal-plugin
rustup target add wasm32-wasip2
```

`cargo opal-plugin new stand-by --id org.example.stand-by` makes a plugin
with a Rust project for its code, ready to change. In its folder:

```bash
cargo opal-plugin build
```

This builds the code for `wasm32-wasip2` and puts it in the folder as
`plugin.wasm`, beside `manifest.json`. Then [pack it](publishing.md#packing).

Without the tool, `cargo build --release --target wasm32-wasip2` and copy
`target/wasm32-wasip2/release/stand_by.wasm` (the crate's name, with `_`
for `-`) into the folder as `plugin.wasm`.

### Try it in Opal

Turn on **Settings › General › Developer mode**. The command palette, and
assistants connected over MCP, then offer:

| Command | What it does |
|---|---|
| `plugin.new` | Makes a new plugin in a folder. |
| `plugin.validate` | Lists what's wrong with the plugin in a folder. |
| `plugin.load_folder` | Adds the plugin in a folder, or adds it again after a change. Its code restarts. |
| `plugin.pack` | Packs the folder into a plugin file, unsigned. |
| `plugin.log` | Shows what the plugin's code logged, and what stopped it. |

A plugin whose code runs for more than 5 seconds at a time, uses more than
64 MiB of memory, or crashes, is turned off, and Opal says so. Turn it on
again in Settings › Integrations once it is fixed.

The complete example is
[`examples/plugins/service-notes`](../../examples/plugins/service-notes).

## What the SDK offers

| Function | What it does |
|---|---|
| `run(id, &args)` | Runs an Opal command or query, such as `service.state` or `live.next_slide`, and returns its answer as JSON. Refused if the plugin's scope doesn't allow it. |
| `settings()` | The plugin's settings, with defaults filled in. |
| `state(key)` | A value kept with `set_state`. |
| `set_state(key, Some(&value))` | Keeps a JSON value between runs. `None` forgets it. State goes when the plugin is removed. |
| `fetch(method, url, headers, body)` | An HTTPS request to a host listed under `permissions.network`. Answers `status`, `headers` and `body`. |
| `log(level, text)` | A line in the plugin's log: `Level::Debug`, `Info`, `Warning` or `Error`. |
| `notify(text)` | A short message in Opal's window. |
| `notify_problem(text)` | The same, shown as a problem. |

`opal_plugin::json!` and `opal_plugin::Value` are `serde_json`'s.

## The sandbox

| | |
|---|---|
| **Opal** | Only through `run`, capped by `permissions.commands`. No `plugin.*` commands. |
| **Files** | Two folders: `/plugin`, the plugin's own files (read only), and `/data`, its data folder (read and write). `/data` is kept when the plugin updates and removed with it. Nothing else. |
| **Network** | Only `fetch`, only to listed hosts, only HTTPS. 30 seconds and 16 MiB a response. A redirect to a host that isn't listed is refused. No sockets. |
| **Memory** | 64 MiB. |
| **Time** | 5 seconds a call (`init`, each command and each event). |
| **Other** | No processes, no native code, no other plugins. |

Each plugin runs on its own thread, outside the part of Opal that keeps
its state, so slow code never holds up the live output. Calls to one
plugin happen one at a time, in order.

A plugin that runs out of memory or time, or crashes, is turned off, and
Opal says so and carries on. Its items, settings and data are kept. Keep
each call short.

## Events

List the events you want in the manifest's `contributes.events`, by their
API names. Opal calls `on_event` with the name and the event as JSON, and
only for those listed.

Some useful ones:

| Event | When |
|---|---|
| `live_slide_changed` | A different slide is live, or the live slide changed. |
| `live_entry_changed` | A different service entry is live, or none. |
| `blank_changed` | The output was blanked or unblanked. |
| `service_changed` | The open service was opened, edited, saved or closed. |
| `library_item_added`, `library_item_changed`, `library_item_removed` | An item in the library came, changed or went. |
| `alert_changed` | An alert was shown, replaced or hidden. |

Every event, with what it carries, is under `event` in
[`opal-api.json`](../../crates/opal-api/schema/opal-api.json).

To know what is there now, ask with a query, such as `service.state` or
`live.state`.

## In other languages

Any language that builds a WebAssembly component of Opal's `plugin` world
works. The interface is
[`crates/opal-plugin/wit/opal-plugin.wit`](../../crates/opal-plugin/wit/opal-plugin.wit),
package `opal:plugin@1.0.0`:

- **Opal offers** (`host`): `run`, `settings`, `get-state`, `set-state`,
  `fetch`, `log` and `notify`.
- **The plugin offers** (`guest`): `init`, `run-command` and `on-event`.

JSON goes across as text. Build the component for WASI preview 2 with your
language's usual tools, such as `jco` for JavaScript, `componentize-py` for
Python or TinyGo for Go, and name it `plugin.wasm`.

## Testing

- Add the packed plugin in Opal, run its commands from the search
  (⌘K or Ctrl+K), and watch its messages.
- Its log is a text file in Opal's data folder, under
  `plugin-logs/<id>.log`.
- Try it with its settings empty or wrong, with the network off, and with
  no service open. Errors should say what to do next.
- After you change it, raise its version and add it again: Opal offers
  **Update** and keeps its settings and data.
