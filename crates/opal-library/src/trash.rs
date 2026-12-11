//! The library's `.trash/` folder.
//!
//! Deleted items and unused files are moved to `.trash/<YYYY-MM-DD>/`,
//! keeping their library-relative path, so a person can find and restore
//! them by hand. Day folders older than [`KEEP_DAYS`] are deleted when the
//! library is opened.

use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use crate::fsio::{self, absolute, parse_date, rename_replacing, unix_seconds, utc_date};

/// The trash folder's name, inside the library folder.
pub const TRASH_DIR: &str = ".trash";

/// How many days the trash keeps things.
pub const KEEP_DAYS: i64 = 30;

/// Moves a library-relative file into today's trash folder and returns
/// where it went (library-relative). An existing file of the same name in
/// the trash gets a `-2`, `-3`… before its extension.
pub(crate) fn move_to_trash(root: &Path, relative: &str, now: SystemTime) -> io::Result<String> {
    let from = absolute(root, relative);
    let day = format!("{TRASH_DIR}/{}", utc_date(now));
    let (stem, extension) = match relative.rsplit_once('.') {
        Some((stem, extension)) if !stem.ends_with('/') && !stem.is_empty() => {
            (stem.to_owned(), format!(".{extension}"))
        }
        _ => (relative.to_owned(), String::new()),
    };
    let mut target = format!("{day}/{relative}");
    let mut n = 2;
    while absolute(root, &target).exists() {
        target = format!("{day}/{stem}-{n}{extension}");
        n += 1;
    }
    let to = absolute(root, &target);
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    rename_replacing(&from, &to)?;
    if let Some(parent) = from.parent() {
        fsio::sync_dir(parent);
    }
    Ok(target)
}

/// Deletes trash day folders more than [`KEEP_DAYS`] old. Returns how many
/// files were deleted. Anything in the trash that is not a day folder is
/// left alone.
pub(crate) fn purge(root: &Path, now: SystemTime) -> usize {
    let today = unix_seconds(now).div_euclid(86_400);
    let Ok(entries) = fs::read_dir(root.join(TRASH_DIR)) else {
        return 0;
    };
    let mut deleted = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(day) = name.to_str().and_then(parse_date) else {
            continue;
        };
        if today - day > KEEP_DAYS && entry.file_type().is_ok_and(|t| t.is_dir()) {
            deleted += count_files(&entry.path());
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    deleted
}

fn count_files(dir: &Path) -> usize {
    fs::read_dir(dir).map_or(0, |entries| {
        entries
            .flatten()
            .map(|entry| match entry.file_type() {
                Ok(t) if t.is_dir() => count_files(&entry.path()),
                _ => 1,
            })
            .sum()
    })
}

/// Finds the file that was at the library-relative path `rel` in the
/// trash (any day), newest first.
pub(crate) fn find_file(root: &Path, rel: &str) -> Option<String> {
    let mut days: Vec<String> = fs::read_dir(root.join(TRASH_DIR))
        .ok()?
        .flatten()
        .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
        .filter(|name| parse_date(name).is_some())
        .collect();
    days.sort_unstable_by(|a, b| b.cmp(a));
    days.into_iter()
        .map(|day| format!("{TRASH_DIR}/{day}/{rel}"))
        .find(|candidate| absolute(root, candidate).is_file())
}

/// The ids of the items in the trash, so their versions are kept while
/// they can still be restored.
pub(crate) fn item_ids(root: &Path) -> std::collections::BTreeSet<opal_model::ItemId> {
    fn walk(dir: &Path, ids: &mut std::collections::BTreeSet<opal_model::ItemId>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                walk(&path, ids);
            } else if path.extension().is_some_and(|ext| ext == "opal")
                && let Ok(bytes) = fs::read(&path)
                && let Ok(loaded) = opal_model::Item::from_slice(&bytes)
            {
                ids.insert(loaded.item.id);
            }
        }
    }
    let mut ids = std::collections::BTreeSet::new();
    walk(&root.join(TRASH_DIR), &mut ids);
    ids
}
