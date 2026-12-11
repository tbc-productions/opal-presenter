//! Plugins: `plugin.inspect`, `plugin.install`,
//! `plugin.list`, `plugin.run`, `plugin.set_enabled`, `plugin.set_setting`
//! and `plugin.remove`, and the commands for making them. Code runs in
//! `opal-plugin-host`, which tests it.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opal_api::{
    ApiError, BlankMode, GetLiveState, GetSettings, InspectPlugin, InstallPlugin, ListPlugins,
    RemovePlugin, RunPlugin, Scope, SetPluginEnabled, SetPluginSetting, SetShortcuts, Unblank,
};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::json;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-core-plugins-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn manifest(version: &str, scope: &str) -> String {
    json!({
        "format": "opal.plugin", "formatVersion": 1,
        "id": "org.example.stream", "version": version, "name": "@name",
        "author": { "name": "Example Church" }, "licence": "MIT",
        "permissions": { "commands": scope },
        "contributes": {
            "commands": [
                { "id": "org.example.stream.blank", "title": "@blank",
                  "run": [{ "command": "live.blank", "args": { "mode": "{{settings.mode}}" } }] },
                { "id": "org.example.stream.sync", "title": "Sync" }
            ],
            "menus": [{ "command": "org.example.stream.blank", "place": "tools" }],
            "presets": [{ "id": "org.example.stream.wide", "name": "Wide", "tree": {} }],
            "settings": { "type": "object", "properties": {
                "mode": { "type": "string", "title": "@mode", "enum": ["black", "logo"],
                          "default": "black" }
            }}
        }
    })
    .to_string()
}

fn plugin_file(dir: &TempDir, version: &str, scope: &str) -> String {
    let path = dir.0.join(format!("stream-{version}-{scope}.opalplugin"));
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, text) in [
        ("manifest.json", manifest(version, scope)),
        (
            "i18n/en-AU/stream.ftl",
            "name = Stream tools\nblank = Blank the stream\nmode = Blank to\n".to_owned(),
        ),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path.to_string_lossy().into_owned()
}

fn core(dir: &TempDir) -> CoreHandle {
    CoreBuilder::new()
        .plugin_dir(dir.0.join("plugins"))
        .settings_file(dir.0.join("settings.json"))
        .spawn()
}

async fn blank(core: &CoreHandle) -> Option<BlankMode> {
    core.ask(GetLiveState {}).await.unwrap().blank
}

#[tokio::test]
async fn a_plugin_is_inspected_installed_run_and_removed() {
    let dir = TempDir::new("lifecycle");
    let core = core(&dir);
    let file = plugin_file(&dir, "1.0.0", "control");

    let check = core
        .ask(InspectPlugin { path: file.clone() })
        .await
        .unwrap();
    assert_eq!(check.plugin.name, "Stream tools");
    assert_eq!(check.plugin.author, "Example Church");
    assert_eq!(check.plugin.scope, Scope::Control);
    assert_eq!(check.installed_version, None);
    assert_eq!(core.ask(ListPlugins {}).await.unwrap().plugins, Vec::new());

    core.dispatch(InstallPlugin { path: file }).await.unwrap();
    let list = core.ask(ListPlugins {}).await.unwrap();
    let plugin = &list.plugins[0];
    assert_eq!(plugin.commands[0].title, "Blank the stream");
    assert_eq!(plugin.menus[0].title, "Blank the stream");
    assert_eq!(plugin.presets[0].name, "Wide");
    assert_eq!(plugin.settings["mode"], "black");
    assert_eq!(
        plugin.settings_schema["properties"]["mode"]["title"],
        "Blank to"
    );
    assert!(plugin.enabled);

    // Its command runs Opal's own, with its settings filled in.
    let run = |command: &str| RunPlugin {
        command: command.into(),
        args: json!({}),
    };
    core.dispatch(run("org.example.stream.blank"))
        .await
        .unwrap();
    assert_eq!(blank(&core).await, Some(BlankMode::Black));
    core.dispatch(Unblank {}).await.unwrap();
    core.dispatch(SetPluginSetting {
        id: "org.example.stream".into(),
        key: "mode".into(),
        value: json!("logo"),
    })
    .await
    .unwrap();
    core.dispatch(run("org.example.stream.blank"))
        .await
        .unwrap();
    assert!(blank(&core).await.is_some());

    // A command that needs code says so; so does a plugin turned off.
    assert!(matches!(
        core.dispatch(run("org.example.stream.sync")).await,
        Err(ApiError::PluginUnavailable { reason, .. }) if reason == "code"
    ));
    core.dispatch(SetPluginEnabled {
        id: "org.example.stream".into(),
        enabled: false,
    })
    .await
    .unwrap();
    assert!(matches!(
        core.dispatch(run("org.example.stream.blank")).await,
        Err(ApiError::PluginUnavailable { reason, .. }) if reason == "off"
    ));

    // Its commands can have shortcuts.
    core.dispatch(SetShortcuts {
        command: "org.example.stream.blank".into(),
        keys: Some(vec!["Mod+Shift+B".into()]),
    })
    .await
    .unwrap();

    core.dispatch(RemovePlugin {
        id: "org.example.stream".into(),
    })
    .await
    .unwrap();
    assert_eq!(core.ask(ListPlugins {}).await.unwrap().plugins, Vec::new());
    let settings = core.ask(GetSettings {}).await.unwrap();
    assert_eq!(settings.plugins.len(), 0);
    assert!(matches!(
        core.dispatch(run("org.example.stream.blank")).await,
        Err(ApiError::PluginNotFound { .. })
    ));
}

#[tokio::test]
async fn a_plugin_runs_only_what_its_scope_allows() {
    let dir = TempDir::new("scope");
    let core = core(&dir);
    core.dispatch(InstallPlugin {
        path: plugin_file(&dir, "1.0.0", "read"),
    })
    .await
    .unwrap();
    // Blanking needs Control; the plugin asked only for Read.
    let run = json!({ "command": "org.example.stream.blank", "args": {} });
    assert!(matches!(
        core.call("plugin.run", run.clone(), Scope::Edit).await,
        Err(ApiError::PermissionDenied { .. })
    ));

    // An update that asks for more says what is new.
    let update = plugin_file(&dir, "1.1.0", "control");
    let check = core
        .ask(InspectPlugin {
            path: update.clone(),
        })
        .await
        .unwrap();
    assert_eq!(check.installed_version.as_deref(), Some("1.0.0"));
    assert_eq!(check.new_permissions, ["commands"]);
    core.dispatch(InstallPlugin { path: update }).await.unwrap();

    // A caller needs the plugin's scope to run its commands.
    assert!(matches!(
        core.call("plugin.run", run.clone(), Scope::Read).await,
        Err(ApiError::PermissionDenied { .. })
    ));
    core.call("plugin.run", run, Scope::Control).await.unwrap();
    assert!(blank(&core).await.is_some());
}

#[tokio::test]
async fn a_file_that_is_not_a_plugin_is_not_added() {
    let dir = TempDir::new("damaged");
    let core = core(&dir);
    let path = dir.0.join("notes.opalplugin");
    std::fs::write(&path, "hello").unwrap();
    assert!(matches!(
        core.dispatch(InstallPlugin {
            path: path.to_string_lossy().into_owned()
        })
        .await,
        Err(ApiError::PluginNotAdded { reason, .. }) if reason == "damaged"
    ));
}

/// Packs the example plugin in `examples/plugins/stream-tools` as a
/// `.opalplugin` file.
fn example_plugin(dir: &TempDir) -> String {
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/stream-tools");
    let path = dir.0.join("stream-tools.opalplugin");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let mut folders = vec![source.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let entry = entry.unwrap().path();
            if entry.is_dir() {
                folders.push(entry);
                continue;
            }
            let name = entry
                .strip_prefix(&source)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&std::fs::read(&entry).unwrap()).unwrap();
        }
    }
    zip.finish().unwrap();
    path.to_string_lossy().into_owned()
}

#[tokio::test]
async fn the_example_plugin_installs_and_runs() {
    let dir = TempDir::new("example");
    let core = core(&dir);
    let file = example_plugin(&dir);
    let check = core
        .ask(InspectPlugin { path: file.clone() })
        .await
        .unwrap();
    assert_eq!(check.plugin.name, "Stream tools");
    core.dispatch(InstallPlugin { path: file }).await.unwrap();

    let list = core.ask(ListPlugins {}).await.unwrap();
    assert_eq!(list.problems, Vec::<String>::new());
    let plugin = &list.plugins[0];
    assert_eq!(plugin.name, "Stream tools");
    assert_eq!(plugin.scope, Scope::Edit);
    assert!(!plugin.has_code);
    let mut places: Vec<&str> = plugin
        .menus
        .iter()
        .map(|menu| menu.place.as_str())
        .collect();
    places.dedup();
    assert_eq!(places.len(), 4, "a menu entry in each place: {places:?}");
    assert_eq!(plugin.presets[0].name, "Stream desk");
    assert_eq!(plugin.settings["blank-to"], "black");
    assert_eq!(plugin.settings["seconds"], 30);
    assert_eq!(
        plugin.settings_schema["properties"]["blank-to"]["enumTitles"][2],
        "Theme background"
    );

    // Stand by blanks the screen as its settings say; back live undoes it.
    let run = |command: &str| RunPlugin {
        command: format!("org.opalpresenter.stream-tools.{command}"),
        args: json!({}),
    };
    core.dispatch(run("stand-by")).await.unwrap();
    assert_eq!(blank(&core).await, Some(BlankMode::Black));
    core.dispatch(run("back-live")).await.unwrap();
    assert_eq!(blank(&core).await, None);

    // Its layout is one Opal can restore.
    core.dispatch(opal_api::RestoreLayout {
        tree: plugin.presets[0].tree.clone(),
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_plugin_is_made_loaded_and_packed() {
    let dir = TempDir::new("made");
    let core = core(&dir);
    let folder = dir.0.join("hello");
    let folder_text = folder.to_string_lossy().into_owned();
    core.dispatch(opal_api::NewPlugin {
        folder: folder_text.clone(),
        plugin: "org.example.hello".into(),
        name: "Hello".into(),
        code: false,
    })
    .await
    .unwrap();
    let check = core
        .ask(opal_api::ValidatePlugin {
            folder: folder_text.clone(),
        })
        .await
        .unwrap();
    assert_eq!(check.problems, Vec::<String>::new());

    // Loaded, it is added; loaded again after a change, it changes.
    core.dispatch(opal_api::LoadPluginFolder {
        folder: folder_text.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        core.ask(ListPlugins {}).await.unwrap().plugins[0].name,
        "Hello"
    );
    let strings = folder.join("i18n/en-AU/hello.ftl");
    let text = std::fs::read_to_string(&strings).unwrap();
    std::fs::write(&strings, text.replace("name = Hello", "name = Hello again")).unwrap();
    core.dispatch(opal_api::LoadPluginFolder {
        folder: folder_text.clone(),
    })
    .await
    .unwrap();
    let list = core.ask(ListPlugins {}).await.unwrap();
    assert_eq!(list.plugins.len(), 1);
    assert_eq!(list.plugins[0].name, "Hello again");
    let log = core
        .ask(opal_api::GetPluginLog {
            id: "org.example.hello".into(),
        })
        .await
        .unwrap();
    assert_eq!(log.text, "");

    let file = dir.0.join("hello.opalplugin");
    core.dispatch(opal_api::PackPlugin {
        folder: folder_text.clone(),
        file: file.to_string_lossy().into_owned(),
    })
    .await
    .unwrap();
    assert!(file.is_file());

    // A broken plugin isn't packed, and says why.
    std::fs::write(folder.join("manifest.json"), "{}").unwrap();
    match core
        .dispatch(opal_api::PackPlugin {
            folder: folder_text,
            file: file.to_string_lossy().into_owned(),
        })
        .await
    {
        Err(ApiError::PluginInvalid { problems }) => assert!(problems.contains("manifest")),
        other => panic!("expected the plugin to be refused, got {other:?}"),
    }
    match core
        .dispatch(opal_api::NewPlugin {
            folder: dir.0.join("other").to_string_lossy().into_owned(),
            plugin: "hello".into(),
            name: "Hello".into(),
            code: false,
        })
        .await
    {
        Err(ApiError::PluginInvalid { .. }) => {}
        other => panic!("expected the id to be refused, got {other:?}"),
    }
}
