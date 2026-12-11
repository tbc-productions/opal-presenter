//! The removal log: a plain-text line for each item deleted, in
//! `logs/Removed items (<computer>).log`, so a shared library shows who
//! removed what. Each computer writes its own file, so sync services never
//! see two computers change one file.

use std::io::Write;
use std::path::{Path, PathBuf};

/// The folder of logs inside a library.
pub const LOGS_DIR: &str = "logs";

/// What a log line records about a removed item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal<'a> {
    /// When, as RFC 3339 in UTC.
    pub at: &'a str,
    /// Your name, if set.
    pub by: Option<&'a str>,
    /// The item's title.
    pub title: &'a str,
    /// Its kind, such as `song`.
    pub kind: &'a str,
    /// Its id.
    pub id: &'a str,
}

/// This computer's log file in library `root`.
#[must_use]
pub fn log_file(root: &Path) -> PathBuf {
    root.join(LOGS_DIR)
        .join(format!("Removed items ({}).log", computer_name()))
}

/// Adds a line for `removal`: time, name (or "Unknown"), type, title and
/// id, separated by tabs.
///
/// # Errors
/// When the folder or file can't be written.
pub fn record(root: &Path, removal: &Removal<'_>) -> std::io::Result<()> {
    let file = log_file(root);
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let clean = |text: &str| text.replace(['\t', '\n', '\r'], " ");
    let line = format!(
        "{}\t{}\t{}\t{}\t{}\n",
        removal.at,
        clean(removal.by.unwrap_or("Unknown")),
        clean(removal.kind),
        clean(removal.title),
        removal.id,
    );
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(line.as_bytes())
}

/// This computer's name, safe in a file name: "Office-iMac" rather than
/// "Office-iMac.local".
pub(crate) fn computer_name() -> String {
    let name = gethostname::gethostname().to_string_lossy().into_owned();
    let name = [".localdomain", ".local", ".lan"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(&name);
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let safe = safe.trim().trim_matches('.').to_owned();
    if safe.is_empty() {
        "this computer".to_owned()
    } else {
        safe
    }
}
