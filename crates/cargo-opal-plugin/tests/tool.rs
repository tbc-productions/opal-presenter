//! `cargo opal-plugin`, run as plugin authors run it.

use std::path::{Path, PathBuf};
use std::process::Command;

fn tool(dir: &Path, args: &[&str]) -> std::process::Output {
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-opal-plugin"))
        .current_dir(dir)
        .arg("opal-plugin")
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cargo-opal-plugin-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_plugin_is_made_packed_and_signed() {
    let dir = folder("made");
    tool(
        &dir,
        &["new", "hello", "--id", "org.example.hello", "--no-code"],
    );
    tool(&dir, &["keygen", "publisher"]);
    // A second key under the same name is refused.
    let again = Command::new(env!("CARGO_BIN_EXE_cargo-opal-plugin"))
        .current_dir(&dir)
        .args(["keygen", "publisher"])
        .output()
        .unwrap();
    assert_ne!(again.status.code(), Some(0));

    // Packed with the key, it is signed with it.
    tool(
        &dir,
        &[
            "pack",
            "hello",
            "--out",
            "signed.opalplugin",
            "--key",
            "publisher.key",
        ],
    );
    let public = std::fs::read_to_string(dir.join("publisher.pub")).unwrap();
    let expected = opal_plugins::signing::Signer::from_public_key(&public).unwrap();
    let package = opal_plugins::package::read(&dir.join("signed.opalplugin"), "0.1.0").unwrap();
    assert_eq!(package.manifest.name, "@name");
    assert_eq!(package.signer.unwrap().fingerprint, expected.fingerprint);

    // Packed without, then signed.
    tool(&dir, &["pack", "hello", "--out", "later.opalplugin"]);
    let later = dir.join("later.opalplugin");
    assert!(
        opal_plugins::package::read(&later, "0.1.0")
            .unwrap()
            .signer
            .is_none()
    );
    tool(
        &dir,
        &["sign", "later.opalplugin", "--key", "publisher.key"],
    );
    let package = opal_plugins::package::read(&later, "0.1.0").unwrap();
    assert_eq!(package.signer.unwrap().fingerprint, expected.fingerprint);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_example_builds_and_packs() {
    let dir = folder("example");
    let example =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/service-notes");
    let copy = dir.join("service-notes");
    std::fs::create_dir_all(copy.join("i18n/en-AU")).unwrap();
    for file in ["manifest.json", "i18n/en-AU/service-notes.ftl"] {
        std::fs::copy(example.join(file), copy.join(file)).unwrap();
    }
    // Code commands without code are refused.
    let refused = Command::new(env!("CARGO_BIN_EXE_cargo-opal-plugin"))
        .args(["pack"])
        .arg(&copy)
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("plugin.wasm"));

    tool(&dir, &["build", example.to_str().unwrap()]);
    assert!(example.join("plugin.wasm").is_file());
    // Copied, not moved: the temporary folder can be on another drive.
    std::fs::copy(example.join("plugin.wasm"), copy.join("plugin.wasm")).unwrap();
    std::fs::remove_file(example.join("plugin.wasm")).unwrap();
    tool(&dir, &["pack", "service-notes"]);
    let file = copy.join("org.opalpresenter.service-notes-1.0.0.opalplugin");
    let package = opal_plugins::package::read(&file, "0.1.0").unwrap();
    assert!(package.manifest.has_code_commands());

    let _ = std::fs::remove_dir_all(&dir);
}
