//! Who wrote an item and when (the `history` object), and the hashes that
//! say whether two copies of an item, or of one arrangement, are the same
//! version.
//!
//! Version files themselves live in the library (`.history/`); this module
//! only describes what goes in an item and how its version is named.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Extra;
use crate::ids::Timestamp;
use crate::item::Item;
use crate::lyrics::Variation;

/// Who wrote this version of an item and when, and where it was copied
/// from if it came by Copy to library.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemHistory {
    /// The name of the person who wrote this version, if they gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When this version was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Timestamp>,
    /// Set only on a version that arrived by Copy to library.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copied: Option<Copied>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// Where a copied version came from, and who copied it when.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copied {
    /// The name of the library it was copied from.
    pub from: String,
    /// Who copied it, if they gave a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When it was copied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Timestamp>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A version hash: 64 lowercase hex digits of BLAKE3.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct VersionHash(String);

impl VersionHash {
    /// The hash of `bytes`.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(blake3::hash(bytes).to_hex().to_string())
    }

    /// A hash read back from text, if it is 64 lowercase hex digits.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        (text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
            .then(|| Self(text.to_owned()))
    }

    /// All 64 hex digits.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first eight hex digits, as used in version file names.
    #[must_use]
    pub fn short(&self) -> &str {
        &self.0[..8]
    }
}

impl std::fmt::Display for VersionHash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The version hash of an item: BLAKE3 of its canonical JSON without the
/// fields that say where or when it was saved rather than what it is.
///
/// Left out: `history`, `modified`, and where each file sits in the
/// library (`assets[].path`; the file's hash stays). Two libraries holding
/// the same words, theme and files get the same hash, whoever saved them
/// and wherever the files were placed. Unknown fields stay in.
#[must_use]
pub fn version_hash(item: &Item) -> VersionHash {
    let mut value: Value = serde_json::from_str(&item.to_canonical_string()).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut value {
        map.remove("history");
        map.remove("modified");
        if let Some(Value::Array(assets)) = map.get_mut("assets") {
            for asset in assets {
                if let Value::Object(asset) = asset {
                    asset.remove("path");
                }
            }
        }
    }
    VersionHash::of(crate::canonical::to_canonical(&value).as_bytes())
}

/// The hash of one arrangement: BLAKE3 of its canonical JSON without its
/// notes. The id stays in, so it names this arrangement's version.
#[must_use]
pub fn arrangement_hash(variation: &Variation) -> VersionHash {
    let mut value = serde_json::to_value(variation).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut value {
        map.remove("notes");
    }
    VersionHash::of(crate::canonical::to_canonical(&value).as_bytes())
}
