//! Library files: pictures, video, sound, presentations and fonts, kept
//! under the names they came with
//! (`docs/format/library-item.md`).
//!
//! - A file added to the library is copied into `.incoming/<hash>/<name>`
//!   (hidden, so nothing lists it) and hashed on the way. A file the
//!   library already has, wherever it is, is used where it is instead.
//! - Saving an item that uses an incoming file puts the file in its place
//!   ([`target_dir`]): a media or presentation item's own file beside the
//!   item, fonts in `fonts/`, and anything else the item adds in
//!   `<item file>.files/`. A name taken there gets a number, as file
//!   managers do (`Sunrise loop (2).mp4`).
//! - Items name files by hash; [`crate::index`] finds them.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::{Duration, SystemTime};

use opal_model::{AssetRef, Body, Item};
use unicode_normalization::UnicodeNormalization;

use crate::fsio::{absolute, rename_replacing, sync_dir, temp_path};

/// The hidden folder new files wait in until an item that uses them is
/// saved.
pub const INCOMING_DIR: &str = ".incoming";

/// Fonts shared by every theme.
pub const FONTS_DIR: &str = "fonts";

/// The ending of the folder beside an item that holds the files it added
/// for itself (`songs/amazing-grace.opal.files/`).
pub const FILES_SUFFIX: &str = ".files";

/// Unused files newer than this are left alone, so a file added for an
/// item that has not been saved yet is not swept away.
pub(crate) const GRACE: Duration = Duration::from_hours(24);

/// The longest file name Opal gives a file, in bytes.
const NAME_BYTES: usize = 120;

/// A file in the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAsset {
    /// The reference items use: `blake3:<hash>`.
    pub asset: AssetRef,
    /// Where it is now, relative to the library folder (in `.incoming/`
    /// until an item that uses it is saved).
    pub path: String,
    /// Its size in bytes.
    pub size: u64,
    /// Whether the library already had it.
    pub existing: bool,
}

/// A file extension safe to use: lowercase ASCII letters and digits, at
/// most 10 of them; `bin` otherwise.
pub(crate) fn clean_extension(extension: Option<&str>) -> String {
    match extension {
        Some(ext)
            if !ext.is_empty()
                && ext.len() <= 10
                && ext.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            ext.to_ascii_lowercase()
        }
        _ => "bin".to_owned(),
    }
}

/// The name and extension of a file name (`("Sunrise loop", ".mp4")`).
/// A name that starts with its only full stop has no extension.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name, ""),
    }
}

/// A file name as Opal keeps it: in Unicode NFC; control characters and
/// `/ \ : * ? " < > |` turned into `-`; no full stops at the start (they
/// would hide it) and no spaces or full stops at the end; names Windows
/// reserves (`con`, `nul`, `com1`…) with ` file` added; and at most 120
/// bytes, keeping the extension. An empty name becomes `file`.
#[must_use]
pub fn clean_name(name: &str) -> String {
    let name: String = name
        .nfc()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let name = name
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' ']);
    let (stem, extension) = split_extension(name);
    let mut stem = stem.trim_end_matches(['.', ' ']).to_owned();
    if stem.is_empty() {
        "file".clone_into(&mut stem);
    }
    if is_reserved(&stem) {
        stem.push_str(" file");
    }
    let extension = if extension.len() > 20 { "" } else { extension };
    let room = NAME_BYTES.saturating_sub(extension.len()).max(1);
    if stem.len() > room {
        let mut cut = room;
        while !stem.is_char_boundary(cut) {
            cut -= 1;
        }
        stem.truncate(cut);
        let trimmed = stem.trim_end_matches(['.', ' ']).len();
        stem.truncate(trimmed);
    }
    format!("{stem}{extension}")
}

/// Whether Windows keeps `stem` for a device (`con`, `com1`…), in any
/// case. Windows reserves these with any extension too.
fn is_reserved(stem: &str) -> bool {
    let lower = stem.to_ascii_lowercase();
    let lower = lower.split('.').next().unwrap_or_default();
    matches!(lower, "con" | "prn" | "aux" | "nul")
        || ((lower.starts_with("com") || lower.starts_with("lpt"))
            && lower.len() == 4
            && lower.as_bytes()[3].is_ascii_digit()
            && lower.as_bytes()[3] != b'0')
}

/// A name for `name` in the folder `dir` (library-relative) that no file
/// there has, ignoring case, and that is not in `planned` (lowercase
/// library paths about to be used): `name` itself, or with ` (2)`, ` (3)`
/// and so on before its extension.
#[must_use]
pub fn free_name(root: &Path, dir: &str, name: &str, planned: &BTreeSet<String>) -> String {
    let taken: BTreeSet<String> = fs::read_dir(absolute(root, dir)).map_or_else(
        |_| BTreeSet::new(),
        |entries| {
            entries
                .flatten()
                .filter_map(|entry| entry.file_name().to_str().map(str::to_lowercase))
                .collect()
        },
    );
    let free = |candidate: &str| {
        let lower = candidate.to_lowercase();
        !taken.contains(&lower) && !planned.contains(&join(dir, &lower))
    };
    if free(name) {
        return name.to_owned();
    }
    let (stem, extension) = split_extension(name);
    (2..u32::MAX)
        .map(|n| format!("{stem} ({n}){extension}"))
        .find(|candidate| free(candidate))
        .unwrap_or_else(|| name.to_owned())
}

/// `dir/name`, or `name` at the top.
pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// The folder of a library-relative path (`""` at the top).
pub(crate) fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Whether a file is a font, by its extension.
fn is_font(name: &str) -> bool {
    let (_, extension) = split_extension(name);
    matches!(
        extension.to_ascii_lowercase().as_str(),
        ".ttf" | ".otf" | ".ttc" | ".otc" | ".woff" | ".woff2"
    )
}

/// The item's own file: a media or presentation item's `content.asset`.
pub(crate) fn own_file(item: &Item) -> Option<&AssetRef> {
    match &item.body {
        Body::Media { content, .. } => Some(&content.asset),
        Body::Presentation { content, .. } => Some(&content.asset),
        _ => None,
    }
}

/// The folder beside an item file that holds the files it added for
/// itself.
#[must_use]
pub fn files_dir(item_path: &str) -> String {
    format!("{item_path}{FILES_SUFFIX}")
}

/// Where a new file `name` with `asset` goes for the item saved at
/// `item_path`: beside it if it is the item's own file, in `fonts/` if it
/// is a font, and in the item's `.files` folder otherwise.
#[must_use]
pub fn target_dir(item: &Item, item_path: &str, asset: &AssetRef, name: &str) -> String {
    if own_file(item) == Some(asset) {
        parent(item_path).to_owned()
    } else if is_font(name) {
        FONTS_DIR.to_owned()
    } else {
        files_dir(item_path)
    }
}

/// Copies `input` into `.incoming/`, hashing it on the way, and returns
/// its hash, size and the temporary file it is in. With `expected`, a file
/// whose hash is different is refused (for packs, whose file names claim
/// a hash).
pub(crate) fn receive(
    root: &Path,
    input: &mut dyn Read,
    expected: Option<&str>,
) -> io::Result<(String, u64, std::path::PathBuf)> {
    let incoming = root.join(INCOMING_DIR);
    fs::create_dir_all(&incoming)?;
    let temp = temp_path(&incoming.join("incoming"));
    let result = (|| {
        let mut output = File::create(&temp)?;
        let mut hasher = blake3::Hasher::new();
        let mut buffer = vec![0; 256 * 1024];
        let mut size = 0_u64;
        loop {
            let read = input.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            output.write_all(&buffer[..read])?;
            size += read as u64;
        }
        output.sync_all()?;
        drop(output);
        let hash = hasher.finalize().to_hex().to_string();
        if expected.is_some_and(|expected| expected != hash) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the file's contents do not match its hash",
            ));
        }
        Ok((hash, size))
    })();
    match result {
        Ok((hash, size)) => Ok((hash, size, temp)),
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error)
        }
    }
}

/// Moves a received file to `.incoming/<hash>/<name>` and returns that
/// path (library-relative). A file already waiting there is kept.
pub(crate) fn hold(root: &Path, temp: &Path, hash: &str, name: &str) -> io::Result<String> {
    if let Some(waiting) = waiting(root, hash) {
        let _ = fs::remove_file(temp);
        return Ok(waiting);
    }
    let rel = format!("{INCOMING_DIR}/{hash}/{}", clean_name(name));
    let target = absolute(root, &rel);
    let dir = target.parent().unwrap_or(root);
    fs::create_dir_all(dir)?;
    rename_replacing(temp, &target)?;
    Ok(rel)
}

/// The incoming file with `hash`, if one is waiting.
pub(crate) fn waiting(root: &Path, hash: &str) -> Option<String> {
    let dir = format!("{INCOMING_DIR}/{hash}");
    fs::read_dir(absolute(root, &dir))
        .ok()?
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
        .find(|name| !name.starts_with('.'))
        .map(|name| format!("{dir}/{name}"))
}

/// Moves a file from `from` to `to` (both library-relative), making the
/// folder it goes in.
pub(crate) fn move_file(root: &Path, from: &str, to: &str) -> io::Result<()> {
    let target = absolute(root, to);
    let dir = target.parent().unwrap_or(root);
    fs::create_dir_all(dir)?;
    rename_replacing(&absolute(root, from), &target)?;
    sync_dir(dir);
    if let Some(left) = absolute(root, from).parent() {
        // An emptied `.incoming/<hash>/` folder goes too.
        if from.starts_with(INCOMING_DIR) {
            let _ = fs::remove_dir(left);
        }
    }
    Ok(())
}

/// Marks a file as used now, so collecting unused files leaves it alone
/// for a while even if no saved item uses it yet.
pub(crate) fn touch(root: &Path, rel: &str) {
    if let Ok(file) = File::options().append(true).open(absolute(root, rel)) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// Removes incoming files that have waited longer than [`GRACE`] (they
/// are copies: the file they came from is still where it was). Returns
/// how many.
pub(crate) fn clear_incoming(root: &Path, now: SystemTime) -> usize {
    let Ok(folders) = fs::read_dir(root.join(INCOMING_DIR)) else {
        return 0;
    };
    let mut removed = 0;
    for folder in folders.flatten() {
        let old = folder
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|time| now.duration_since(time).unwrap_or_default() > GRACE);
        if !old {
            continue;
        }
        let path = folder.path();
        let removed_ok = if path.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        if removed_ok.is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Whether a library-relative file is one Opal keeps for items, so it may
/// go to the trash when nothing uses it: anything in `fonts/` or an item's
/// `.files` folder, and pictures, video, sound and presentations anywhere.
pub(crate) fn is_collectable(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let (_, extension) = split_extension(name);
    let extension = extension.trim_start_matches('.');
    rel.starts_with(&format!("{FONTS_DIR}/"))
        || rel
            .split('/')
            .any(|part| part.len() > FILES_SUFFIX.len() && part.ends_with(FILES_SUFFIX))
        || opal_model::media::MediaType::from_extension(extension).is_some()
        || opal_model::presentation::PresentationType::from_extension(extension).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned_as_the_format_says() {
        assert_eq!(clean_name("Sunrise loop.mp4"), "Sunrise loop.mp4");
        assert_eq!(
            clean_name("a/b\\c:d*e?f\"g<h>i|j.png"),
            "a-b-c-d-e-f-g-h-i-j.png"
        );
        assert_eq!(clean_name("tab\there.jpg"), "tab-here.jpg");
        assert_eq!(clean_name("notes. . "), "notes");
        assert_eq!(clean_name(".hidden.png"), "hidden.png");
        assert_eq!(clean_name("CON.txt"), "CON file.txt");
        assert_eq!(clean_name("com1"), "com1 file");
        assert_eq!(clean_name("com0.png"), "com0.png");
        assert_eq!(clean_name(""), "file");
        assert_eq!(clean_name(".png"), "png");
        // NFC: a decomposed é becomes one character.
        assert_eq!(clean_name("Cafe\u{301}.jpg"), "Caf\u{e9}.jpg");
        let long = format!("{}.mp4", "é".repeat(100));
        let cleaned = clean_name(&long);
        assert!(cleaned.len() <= 120, "{}", cleaned.len());
        assert!(cleaned.ends_with("é.mp4"));
    }

    #[test]
    fn clashing_names_get_a_number_ignoring_case() {
        let dir = std::env::temp_dir().join(format!("opal-free-name-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("media")).unwrap();
        fs::write(dir.join("media/Sunrise Loop.MP4"), b"x").unwrap();
        let planned = BTreeSet::from(["media/sunrise loop (2).mp4".to_owned()]);
        assert_eq!(
            free_name(&dir, "media", "sunrise loop.mp4", &planned),
            "sunrise loop (3).mp4"
        );
        assert_eq!(free_name(&dir, "media", "Other.mp4", &planned), "Other.mp4");
        assert_eq!(free_name(&dir, "fonts", "A.ttf", &planned), "A.ttf");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_kept_for_items_can_be_collected() {
        assert!(is_collectable("fonts/A.ttf"));
        assert!(is_collectable("themes/dark.opal.files/notes.txt"));
        assert!(is_collectable("media/2026/12/Sunrise loop.mp4"));
        assert!(!is_collectable("README.txt"));
        assert!(!is_collectable("media/notes.txt"));
    }
}
