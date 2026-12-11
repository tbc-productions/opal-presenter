//! Every Fluent message the interface asks for by name exists.
//!
//! A missing message shows its id to people (`service-add-to-loop` in a
//! menu), so this reads the interface's Rust sources for the message ids
//! written out in calls (`t("…")`, `text("…")`, `text_with("…", …)` and
//! `attribute("…", …)`) and checks each is in the bundled Fluent files.
//! Many setters use a local `t` that puts a prefix in front
//! (`t("new-slide")` for `ribbon-new-slide`), so an id given to `t` also
//! counts when some message ends with it. Ids built at run time are
//! covered by the tests of the code that builds them.

use std::path::{Path, PathBuf};

use opal_ui::text;

/// The calls whose first argument is a message id.
const CALLS: &[&str] = &["t(", "text(", "text_with(", "attribute("];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("the source folder can be read") {
        let path = entry.expect("a source entry").path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

/// Whether `text` could be a message id: lower case words joined by `-`.
fn looks_like_id(text: &str) -> bool {
    text.contains('-')
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !text.starts_with('-')
        && !text.ends_with('-')
}

/// The message ids written out in `source`, with their line numbers.
fn ids(source: &str) -> Vec<(usize, String, bool)> {
    let mut out = Vec::new();
    for (number, line) in source.lines().enumerate() {
        for call in CALLS {
            let mut rest = line;
            while let Some(at) = rest.find(call) {
                // `t(` must be its own word, not the end of `set(`.
                let before = rest[..at].chars().next_back();
                rest = &rest[at + call.len()..];
                if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                    continue;
                }
                let Some(quoted) = rest.trim_start().strip_prefix('"') else {
                    continue;
                };
                let Some(end) = quoted.find('"') else {
                    continue;
                };
                let id = &quoted[..end];
                if looks_like_id(id) {
                    out.push((number + 1, id.to_owned(), *call == "t("));
                }
            }
        }
    }
    out
}

#[test]
fn finds_ids_in_calls() {
    let found =
        ids(r#"let a = t("one-two"); text.text_with("three-four", &[]); set("no-no"); t(x)"#);
    let found: Vec<&str> = found.iter().map(|(_, id, _)| id.as_str()).collect();
    assert_eq!(found, ["one-two", "three-four"]);
}

#[test]
fn every_message_asked_for_exists() {
    let localiser = text::localiser();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    files.sort();
    let messages: Vec<String> = text::FLUENT_EN_AU
        .iter()
        .flat_map(|file| file.lines())
        .filter_map(|line| line.split_once(" =").map(|(id, _)| id.trim().to_owned()))
        .filter(|id| looks_like_id(id))
        .collect();
    let mut missing = Vec::new();
    for file in &files {
        let source = std::fs::read_to_string(file).expect("a source file can be read");
        for (line, id, prefixed) in ids(&source) {
            let suffix = format!("-{id}");
            let found = localiser.has(&id)
                || (prefixed && messages.iter().any(|message| message.ends_with(&suffix)));
            if !found {
                missing.push(format!(
                    "{}:{line} `{id}`",
                    file.strip_prefix(&root).unwrap_or(file).display()
                ));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "no Fluent message for:\n{}",
        missing.join("\n")
    );
}
