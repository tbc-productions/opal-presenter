//! The library settings log: a plain-text line for each change to a
//! library's sharing and history settings, in
//! `logs/Library settings (<computer>).log`, so a shared library shows who
//! turned what off. Each computer writes its own file, as with the removal
//! log.

use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};

use opal_model::manifest::LibraryManifest;

use crate::removals::{LOGS_DIR, computer_name};

/// This computer's settings log in library `root`.
#[must_use]
pub fn log_file(root: &Path) -> PathBuf {
    root.join(LOGS_DIR)
        .join(format!("Library settings ({}).log", computer_name()))
}

/// The settings that differ from `before` to `after`, as the log names
/// them: `shared` and `require_name` with `on` or `off`, and
/// `versions_to_keep` with its number.
#[must_use]
pub fn changes(before: &LibraryManifest, after: &LibraryManifest) -> Vec<(&'static str, String)> {
    let switch = |on: bool| if on { "on" } else { "off" }.to_owned();
    let mut changed = Vec::new();
    if before.shared != after.shared {
        changed.push(("shared", switch(after.shared)));
    }
    if before.require_contributor_name != after.require_contributor_name {
        changed.push(("require_name", switch(after.require_contributor_name)));
    }
    if before.versions_to_keep != after.versions_to_keep {
        changed.push(("versions_to_keep", after.versions_to_keep.to_string()));
    }
    changed
}

/// Adds a line for each change: time, name (or "Unknown"), setting and new
/// value, separated by tabs.
///
/// # Errors
/// When the folder or file can't be written.
pub fn record(
    root: &Path,
    at: &str,
    by: Option<&str>,
    changes: &[(&str, String)],
) -> std::io::Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let file = log_file(root);
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let by = by.unwrap_or("Unknown").replace(['\t', '\n', '\r'], " ");
    let mut lines = String::new();
    for (setting, value) in changes {
        let _ = writeln!(lines, "{at}\t{by}\t{setting}\t{value}");
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(lines.as_bytes())
}
