//! Recognising the names sync clients and file managers give copies.
//!
//! When two files share an item id, their names say a lot about how that
//! happened: `Amazing Grace (Tyler's conflicted copy 2026-11-29).opal` is
//! Dropbox keeping both sides of a conflict, while `amazing-grace copy.opal`
//! is someone duplicating the file in Finder, probably to make a new song
//! from it.

use serde::{Deserialize, Serialize};

/// A sync client that keeps both sides of a conflict as two files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncClient {
    /// `name (Someone's conflicted copy 2026-11-29).opal`
    Dropbox,
    /// `name-COMPUTERNAME.opal`
    OneDrive,
    /// `name 2.opal`
    ICloud,
    /// `name.sync-conflict-20261129-101500-ABCDEFG.opal`
    Syncthing,
    /// `name (conflicted copy 2026-11-29 101500).opal`
    Nextcloud,
}

/// What a file's name says about where it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type", content = "client")]
pub enum CopyName {
    /// A sync client's conflicted copy.
    SyncConflict(SyncClient),
    /// A copy made in a file manager (`name copy.opal`,
    /// `name - Copy.opal`, `name (copy).opal`, `name (2).opal`).
    Copy,
}

/// What `path`'s file name says, if it looks like a copy.
#[must_use]
pub fn classify(path: &str) -> Option<CopyName> {
    let name = path.rsplit('/').next()?;
    let stem = name
        .rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .trim_end();
    let lower = stem.to_lowercase();

    if lower.contains(".sync-conflict-") {
        return Some(CopyName::SyncConflict(SyncClient::Syncthing));
    }
    if let Some(at) = lower.find("conflicted copy") {
        // Nextcloud adds a time (`2026-11-29 101500`); Dropbox only a date.
        let after = &lower[at + "conflicted copy".len()..];
        let has_time = after
            .split(|c: char| !c.is_ascii_digit())
            .any(|digits| digits.len() == 6);
        return Some(CopyName::SyncConflict(if has_time {
            SyncClient::Nextcloud
        } else {
            SyncClient::Dropbox
        }));
    }
    if is_copy(&lower) {
        return Some(CopyName::Copy);
    }
    if has_computer_name(stem) {
        return Some(CopyName::SyncConflict(SyncClient::OneDrive));
    }
    if let Some((base, number)) = stem.rsplit_once(' ')
        && !base.is_empty()
        && number.len() <= 3
        && number.bytes().all(|b| b.is_ascii_digit())
        && number != "0"
        && number != "1"
    {
        return Some(CopyName::SyncConflict(SyncClient::ICloud));
    }
    None
}

/// File managers' copy names, in lowercase.
fn is_copy(lower: &str) -> bool {
    let finder = lower.ends_with(" copy")
        || lower
            .rsplit_once(" copy ")
            .is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let windows = lower.ends_with(" - copy")
        || lower.rsplit_once(" - copy (").is_some_and(|(_, rest)| {
            rest.strip_suffix(')')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        });
    let gnome = lower.ends_with(" copy)")
        && lower
            .rsplit_once(" (")
            .is_some_and(|(_, rest)| rest.ends_with("copy)"));
    let numbered = lower.rsplit_once(" (").is_some_and(|(base, rest)| {
        !base.is_empty()
            && rest.strip_suffix(')').is_some_and(|n| {
                !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit())
            })
    });
    finder || windows || gnome || lower.ends_with(" (copy)") || numbered
}

/// Whether the name ends in `-COMPUTERNAME`, as `OneDrive` names the copy it
/// keeps from another computer. Opal's own file names are lowercase, so an
/// upper-case ending stands out.
fn has_computer_name(stem: &str) -> bool {
    // The longest ending of upper-case letters, digits and hyphens.
    let suffix_start = stem
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '-')
        .last()
        .map_or(stem.len(), |(i, _)| i);
    let suffix = stem[suffix_start..].trim_start_matches('-');
    let base = &stem[..stem.len() - suffix.len()];
    base.ends_with('-')
        && base.len() > 1
        && (3..=15).contains(&suffix.len())
        && suffix.bytes().any(|b| b.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::{CopyName, SyncClient, classify};

    #[test]
    fn recognises_sync_clients() {
        use SyncClient::{Dropbox, ICloud, Nextcloud, OneDrive, Syncthing};
        for (name, client) in [
            (
                "songs/Amazing Grace (Tyler's conflicted copy 2026-11-29).opal",
                Dropbox,
            ),
            (
                "songs/amazing-grace (conflicted copy 2026-11-29).opal",
                Dropbox,
            ),
            (
                "songs/amazing-grace (Case Conflict) (conflicted copy).opal",
                Dropbox,
            ),
            (
                "songs/amazing-grace (conflicted copy 2026-11-29 101500).opal",
                Nextcloud,
            ),
            ("songs/amazing-grace-DESKTOP-4F3K2.opal", OneDrive),
            ("songs/amazing-grace-LAPTOP.opal", OneDrive),
            ("songs/amazing-grace 2.opal", ICloud),
            (
                "songs/amazing-grace.sync-conflict-20261129-101500-ABCDEFG.opal",
                Syncthing,
            ),
        ] {
            assert_eq!(
                classify(name),
                Some(CopyName::SyncConflict(client)),
                "{name}"
            );
        }
    }

    #[test]
    fn recognises_file_manager_copies() {
        for name in [
            "songs/amazing-grace copy.opal",
            "songs/amazing-grace copy 2.opal",
            "songs/amazing-grace - Copy.opal",
            "songs/amazing-grace - Copy (3).opal",
            "songs/amazing-grace (copy).opal",
            "songs/amazing-grace (another copy).opal",
            "songs/amazing-grace (2).opal",
        ] {
            assert_eq!(classify(name), Some(CopyName::Copy), "{name}");
        }
    }

    #[test]
    fn leaves_ordinary_names_alone() {
        for name in [
            "songs/amazing-grace.opal",
            "songs/amazing-grace-2.opal",
            "songs/psalm-23.opal",
            "songs/how-great-thou-art.opal",
            "songs/Psalm 1.opal",
            "songs/10000-reasons.opal",
            "songs/O Come All Ye Faithful.opal",
            "songs/be-thou-my-vision-kjv.opal",
        ] {
            assert_eq!(classify(name), None, "{name}");
        }
    }
}
