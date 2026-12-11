//! The files an item uses, and where they are.
//!
//! An item lists each file it uses once, in `assets`, as a path from the
//! library folder and the BLAKE3 hash of the file's contents
//! ([`AssetEntry`]). Everywhere else in the item a file is named by its
//! hash (`"blake3:<hash>"`, an [`AssetRef`]) and found through that list.
//! The hash is the file's identity; the path is a hint the library corrects
//! when the file has moved.
//!
//! [`locations`] is the table the open library keeps of where each file is
//! now, so code that draws or plays a file (which knows only the library
//! folder and the reference) can find it.

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::AssetRef;

/// One file an item uses: where it is and what it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetEntry {
    /// Where the file is, from the library folder, with `/` between
    /// folders, in Unicode NFC. Empty while the library has not placed it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// The BLAKE3 hash of the file's contents, as 64 lowercase hex digits.
    pub blake3: String,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl AssetEntry {
    /// The entry for `asset` at `path`.
    #[must_use]
    pub fn new(asset: &AssetRef, path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            blake3: asset.hash().unwrap_or(asset.as_str()).to_owned(),
            extra: Extra::new(),
        }
    }

    /// The reference other fields use for this file (`blake3:<hash>`).
    #[must_use]
    pub fn asset(&self) -> AssetRef {
        AssetRef::new(format!("blake3:{}", self.blake3))
    }

    /// Whether `blake3` is 64 lowercase hex digits.
    #[must_use]
    pub fn has_valid_hash(&self) -> bool {
        self.asset().is_valid()
    }

    /// The hash, if it is well formed.
    #[must_use]
    pub fn hash(&self) -> Option<&str> {
        self.has_valid_hash().then_some(self.blake3.as_str())
    }

    /// The file's name: the last part of its path.
    #[must_use]
    pub fn file_name(&self) -> Option<&str> {
        self.path.rsplit('/').next().filter(|name| !name.is_empty())
    }
}

/// Whether `path` is a well-formed library path: relative, with `/`
/// between parts, no empty, `.` or `..` parts, no `\`, and no drive
/// letter.
#[must_use]
pub fn is_library_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\\')
        && !path.contains(':')
        && !path.starts_with('/')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Where each library's files are now, by hash.
///
/// The open library fills this in as it reads items and finds files; the
/// renderer, outputs and players look files up here by the library folder
/// and the file's hash. It holds paths only and does no IO.
pub mod locations {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{LazyLock, PoisonError, RwLock};

    type Table = HashMap<PathBuf, HashMap<String, String>>;

    static TABLE: LazyLock<RwLock<Table>> = LazyLock::new(|| RwLock::new(HashMap::new()));

    /// Records that the file with `hash` is at `path` (relative to the
    /// library folder `root`).
    pub fn record(root: &Path, hash: &str, path: &str) {
        let mut table = TABLE.write().unwrap_or_else(PoisonError::into_inner);
        table
            .entry(root.to_owned())
            .or_default()
            .insert(hash.to_owned(), path.to_owned());
    }

    /// Records many files at once, replacing what was known of them.
    pub fn record_all<'a>(root: &Path, found: impl IntoIterator<Item = (&'a str, &'a str)>) {
        let mut table = TABLE.write().unwrap_or_else(PoisonError::into_inner);
        let library = table.entry(root.to_owned()).or_default();
        for (hash, path) in found {
            library.insert(hash.to_owned(), path.to_owned());
        }
    }

    /// Forgets the file with `hash`.
    pub fn forget(root: &Path, hash: &str) {
        let mut table = TABLE.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(library) = table.get_mut(root) {
            library.remove(hash);
        }
    }

    /// Forgets everything about the library at `root`.
    pub fn clear(root: &Path) {
        TABLE
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(root);
    }

    /// Where the file with `hash` is, relative to `root`, if known.
    #[must_use]
    pub fn lookup(root: &Path, hash: &str) -> Option<String> {
        let table = TABLE.read().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = table.get(root).and_then(|library| library.get(hash)) {
            return Some(found.clone());
        }
        // The library keeps its folder with links resolved.
        let real = crate::real_path::real_path(root).ok()?;
        table.get(&real)?.get(hash).cloned()
    }

    /// Every file known in the library at `root`, as (hash, path).
    #[must_use]
    pub fn all(root: &Path) -> Vec<(String, String)> {
        let table = TABLE.read().unwrap_or_else(PoisonError::into_inner);
        table.get(root).map_or_else(Vec::new, |library| {
            library
                .iter()
                .map(|(hash, path)| (hash.clone(), path.clone()))
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_name_their_file_by_hash() {
        let hash = "ab".repeat(32);
        let entry = AssetEntry::new(&AssetRef::blake3(&hash), "media/2026/12/Sunrise loop.mp4");
        assert_eq!(entry.blake3, hash);
        assert_eq!(entry.asset(), AssetRef::blake3(&hash));
        assert_eq!(entry.file_name(), Some("Sunrise loop.mp4"));
        assert!(entry.has_valid_hash());
    }

    #[test]
    fn library_paths_stay_inside_the_library() {
        assert!(is_library_path("media/Easter/Sunrise loop (2).mp4"));
        for bad in ["", "/etc/passwd", "../x", "a//b", "a/./b", "c:/x", "a\\b"] {
            assert!(!is_library_path(bad), "{bad}");
        }
    }

    #[test]
    fn the_table_finds_files_by_library_and_hash() {
        let root = Path::new("/nowhere/opal-test-library");
        locations::record(root, "aa", "fonts/A.ttf");
        assert_eq!(
            locations::lookup(root, "aa").as_deref(),
            Some("fonts/A.ttf")
        );
        locations::forget(root, "aa");
        assert_eq!(locations::lookup(root, "aa"), None);
    }

    use std::path::Path;
}
