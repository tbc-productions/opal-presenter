//! The example plugin with code (`examples/plugins/service-notes`): built
//! for `wasm32-wasip2`, packed, signed, installed and run.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use opal_api::{
    ApiError, Event, InspectPlugin, InstallPlugin, ListPlugins, LoadSlides, NextSlide, RunPlugin,
    SetPluginEnabled, SetPluginSetting,
};
use opal_core::CoreBuilder;
use opal_plugin_host::PluginHost;
use opal_plugins::signing::{Digest, PUBLIC_KEY_FILE, SIGNATURE_FILE};
use serde_json::json;

const ID: &str = "org.opalpresenter.service-notes";

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Builds both test plugins' code, once, and returns the `.wasm` file of
/// `crate_name` (with underscores).
fn build(crate_name: &str) -> Vec<u8> {
    static TARGET: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let target = TARGET.get_or_init(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = std::process::Command::new(&cargo)
            .current_dir(workspace())
            .args([
                "build",
                "-q",
                "-p",
                "opal-example-service-notes",
                "-p",
                "opal-test-misbehaving-plugin",
                "--target",
                "wasm32-wasip2",
                "--release",
            ])
            .status()
            .unwrap();
        assert!(status.success(), "the test plugins didn't build");
        let metadata = std::process::Command::new(&cargo)
            .current_dir(workspace())
            .args(["metadata", "--format-version", "1", "--no-deps"])
            .output()
            .unwrap();
        let metadata: serde_json::Value = serde_json::from_slice(&metadata.stdout).unwrap();
        PathBuf::from(metadata["target_directory"].as_str().unwrap())
    });
    std::fs::read(target.join(format!("wasm32-wasip2/release/{crate_name}.wasm"))).unwrap()
}

/// The example's files, by their names in the plugin.
fn files(code: &[u8]) -> Vec<(String, Vec<u8>)> {
    let folder = workspace().join("examples/plugins/service-notes");
    vec![
        (
            "manifest.json".into(),
            std::fs::read(folder.join("manifest.json")).unwrap(),
        ),
        (
            "i18n/en-AU/service-notes.ftl".into(),
            std::fs::read(folder.join("i18n/en-AU/service-notes.ftl")).unwrap(),
        ),
        ("plugin.wasm".into(), code.to_vec()),
    ]
}

/// Packs `files` as a plugin file, signed with a new key if `sign`.
fn pack(dir: &Path, name: &str, mut files: Vec<(String, Vec<u8>)>, sign: bool) -> String {
    if sign {
        let mut digest = Digest::default();
        for (name, bytes) in &files {
            digest.add(name, bytes.as_slice()).unwrap();
        }
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
            .unwrap();
        let signature = minisign::sign(
            Some(&pair.pk),
            &pair.sk,
            digest.text().as_bytes(),
            None,
            None,
        )
        .unwrap();
        files.push((
            PUBLIC_KEY_FILE.into(),
            pair.pk.to_box().unwrap().to_string().into_bytes(),
        ));
        files.push((SIGNATURE_FILE.into(), signature.to_string().into_bytes()));
    }
    let path = dir.join(name);
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, bytes) in files {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap();
    path.to_string_lossy().into_owned()
}

/// Waits for the next plugin notice.
async fn notice(events: &mut tokio::sync::broadcast::Receiver<opal_api::EventRecord>) -> String {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Ok(record) = events.recv().await
                && let Event::PluginNotice { text, .. } = record.event
            {
                return text;
            }
        }
    })
    .await
    .expect("the plugin said nothing")
}

/// A new, empty folder for a test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("opal-plugin-host-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test(flavor = "multi_thread")]
async fn the_example_plugin_runs_its_code() {
    let dir = folder("example");
    let wasm = build("opal_example_service_notes");

    let host = PluginHost::new(&dir, tokio::runtime::Handle::current()).unwrap();
    let core = CoreBuilder::new()
        .plugin_dir(dir.join("plugins"))
        .settings_file(dir.join("settings.json"))
        .plugin_code_port(host.port())
        .spawn();
    host.attach(core.clone());
    let mut events = core.subscribe();

    // Signed, it installs, and says who signed it.
    let signed = pack(&dir, "signed.opalplugin", files(&wasm), true);
    let check = core
        .ask(InspectPlugin {
            path: signed.clone(),
        })
        .await
        .unwrap();
    assert!(check.plugin.signed);
    assert!(check.plugin.has_code);
    core.dispatch(InstallPlugin { path: signed }).await.unwrap();
    let list = core.ask(ListPlugins {}).await.unwrap();
    assert_eq!(list.plugins[0].events, ["live_slide_changed"]);

    // Its code reads the service and says so.
    let run = |command: &str| RunPlugin {
        command: format!("{ID}.{command}"),
        args: json!({}),
    };
    core.dispatch(run("count")).await.unwrap();
    assert!(
        notice(&mut events)
            .await
            .starts_with("0 items in the service; 0 slides")
    );

    // It hears about slides going live, and keeps count between runs.
    core.dispatch(LoadSlides {
        slides: vec!["One".into(), "Two".into(), "Three".into()],
    })
    .await
    .unwrap();
    core.dispatch(NextSlide {}).await.unwrap();
    core.dispatch(NextSlide {}).await.unwrap();
    let mut shown = String::new();
    for _ in 0..50 {
        core.dispatch(run("count")).await.unwrap();
        shown = notice(&mut events).await;
        if shown.contains("3 slides") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(shown.contains("3 slides shown"), "{shown}");

    // A host its manifest doesn't list is refused, and its message shown.
    core.dispatch(SetPluginSetting {
        id: ID.into(),
        key: "feed".into(),
        value: json!("https://elsewhere.example.com/notes.json"),
    })
    .await
    .unwrap();
    match core.dispatch(run("check-feed")).await {
        Err(ApiError::PluginCommandFailed { message, .. }) => {
            assert!(
                message.contains("may not reach elsewhere.example.com"),
                "{message}"
            );
        }
        other => panic!("expected the host to be refused, got {other:?}"),
    }
    assert!(host.log(ID).contains("started"));

    // An update signed with another key, or not signed, is flagged.
    for (name, sign) in [
        ("other-key.opalplugin", true),
        ("unsigned.opalplugin", false),
    ] {
        let path = pack(&dir, name, files(&wasm), sign);
        let check = core.ask(InspectPlugin { path }).await.unwrap();
        assert!(check.key_changed, "{name}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn misbehaving_code_is_stopped() {
    const MISBEHAVING: &str = "org.example.misbehaving";
    let dir = folder("misbehaving");
    let source = workspace().join("crates/opal-plugin-host/tests/misbehaving");
    let files = vec![
        (
            "manifest.json".to_owned(),
            std::fs::read(source.join("manifest.json")).unwrap(),
        ),
        (
            "plugin.wasm".to_owned(),
            build("opal_test_misbehaving_plugin"),
        ),
    ];
    let path = pack(&dir, "misbehaving.opalplugin", files, false);

    let host = PluginHost::new(&dir, tokio::runtime::Handle::current()).unwrap();
    let core = CoreBuilder::new()
        .plugin_dir(dir.join("plugins"))
        .settings_file(dir.join("settings.json"))
        .plugin_code_port(host.port())
        .spawn();
    host.attach(core.clone());
    core.dispatch(InstallPlugin { path }).await.unwrap();
    let run = |command: &str| RunPlugin {
        command: format!("{MISBEHAVING}.{command}"),
        args: json!({}),
    };
    let enabled = |core: opal_core::CoreHandle| async move {
        core.ask(ListPlugins {}).await.unwrap().plugins[0].enabled
    };

    // A failure it reports is shown, and it carries on.
    match core.dispatch(run("fail")).await {
        Err(ApiError::PluginCommandFailed { name, message }) => {
            assert_eq!(name, "Misbehaving");
            assert_eq!(message, "That didn’t work.");
        }
        other => panic!("expected the plugin's failure, got {other:?}"),
    }
    core.dispatch(run("fine")).await.unwrap();

    // It can't reach the commands that manage plugins.
    match core.dispatch(run("plugins")).await {
        Err(ApiError::PluginCommandFailed { message, .. }) => {
            assert!(message.contains("can't run `plugin.list`"), "{message}");
        }
        other => panic!("expected plugin.list to be refused, got {other:?}"),
    }

    // Running too long stops it and turns it off.
    let started = std::time::Instant::now();
    match core.dispatch(run("spin")).await {
        Err(ApiError::PluginStopped { problem, .. }) => {
            assert!(problem.contains("more than 5 seconds"), "{problem}");
        }
        other => panic!("expected the plugin to be stopped, got {other:?}"),
    }
    assert!(started.elapsed() < Duration::from_secs(10));
    for _ in 0..50 {
        if !enabled(core.clone()).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!enabled(core.clone()).await, "it wasn't turned off");
    assert!(host.log(MISBEHAVING).contains("stopped"));

    // Turned on again, it starts afresh; using too much memory stops it.
    core.dispatch(SetPluginEnabled {
        id: MISBEHAVING.into(),
        enabled: true,
    })
    .await
    .unwrap();
    core.dispatch(run("fine")).await.unwrap();
    match core.dispatch(run("grow")).await {
        Err(ApiError::PluginStopped { problem, .. }) => {
            assert!(problem.contains("memory"), "{problem}");
        }
        other => panic!("expected the plugin to be stopped, got {other:?}"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}
