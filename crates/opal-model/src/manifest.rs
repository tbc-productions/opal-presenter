//! The library manifest (`library.opal-library`) and custom metadata
//! fields.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Extra;
use crate::canonical::to_canonical;
use crate::error::LoadError;
use crate::ids::{ItemId, MetadataKey};
use crate::item::{Kind, typed};
use crate::migrate::{MANIFEST_MIGRATIONS, VersionStatus, migrate, read_object};
use crate::names::named_enum;
use crate::theme::LibraryThemes;

/// The `format` of library manifests.
pub const MANIFEST_FORMAT: &str = "opal-library";

/// The manifest format version this version of Opal writes.
pub const MANIFEST_VERSION: u32 = 1;

/// The file name of a library's manifest.
pub const MANIFEST_FILE_NAME: &str = "library.opal-library";

/// A library's manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryManifest {
    /// The format version.
    pub version: u32,
    /// The library's identity. Caches (such as the search index) are kept
    /// by this id, outside the library folder.
    pub id: ItemId,
    /// The library's name.
    #[serde(default)]
    pub name: String,
    /// Custom metadata fields Opal shows in editors and lets people search,
    /// sort and filter by.
    #[serde(default)]
    pub fields: Vec<FieldDefinition>,
    /// The themes used when nothing more particular is set: the default
    /// theme and the Bible theme.
    #[serde(default, skip_serializing_if = "LibraryThemes::is_empty")]
    pub themes: LibraryThemes,
    /// Searches saved under a name, for the Media and Presentations tabs.
    #[serde(
        rename = "savedFilters",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub saved_filters: Vec<SavedFilter>,
    /// Languages of the library's own, such as a local creole, with the
    /// names people see.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<CustomLanguage>,
    /// A library several people use, kept in a shared folder. Opal tells
    /// people with it in their list when someone else adds or changes
    /// something.
    #[serde(default, skip_serializing_if = "is_false")]
    pub shared: bool,
    /// How many earlier versions of each item to keep, 0 to 50.
    #[serde(
        rename = "versionsToKeep",
        default = "default_versions_to_keep",
        skip_serializing_if = "is_default_versions_to_keep"
    )]
    pub versions_to_keep: u32,
    /// Whether adding, changing or removing items needs the person's name.
    #[serde(
        rename = "requireContributorName",
        default,
        skip_serializing_if = "is_false"
    )]
    pub require_contributor_name: bool,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// The number of versions a library keeps of each item unless it says.
pub const DEFAULT_VERSIONS_TO_KEEP: u32 = 10;
/// The most versions a library may keep of each item.
pub const MAX_VERSIONS_TO_KEEP: u32 = 50;

const fn default_versions_to_keep() -> u32 {
    DEFAULT_VERSIONS_TO_KEEP
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
const fn is_default_versions_to_keep(value: &u32) -> bool {
    *value == DEFAULT_VERSIONS_TO_KEEP
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

impl LibraryManifest {
    /// How many versions to keep, within the allowed range.
    #[must_use]
    pub fn versions_to_keep(&self) -> usize {
        self.versions_to_keep.min(MAX_VERSIONS_TO_KEEP) as usize
    }
}

/// A language of the library's own: songs are translated into it under
/// its tag, and people see its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomLanguage {
    /// Its tag, with a private-use part: `en-x-kriol` is spell checked as
    /// English, `und-x-kriol` not at all.
    pub tag: crate::ids::LanguageTag,
    /// The name people see, such as "Kriol".
    pub name: String,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A search saved under a name: what was typed, the folder, the tags and
/// the types chosen in one of the library's tabs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedFilter {
    /// Its name, unique (ignoring case) within its tab.
    pub name: String,
    /// The tab it belongs to: `media` or `presentations`.
    pub tab: String,
    /// The words searched for.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub query: String,
    /// Only items in this folder of the tab (and the folders in it), such
    /// as `Backgrounds/Christmas`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Only items with all of these tags.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Only these types (`image`, `video`, `audio`, `live_feed`; `pdf`,
    /// `slides` and so on); every type when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
    /// Only favourites.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favourites: bool,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A custom metadata field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDefinition {
    /// The metadata key items use, such as `org.mychurch:campus`.
    pub key: MetadataKey,
    /// The label people see.
    #[serde(default)]
    pub label: String,
    /// What kind of value it holds.
    #[serde(rename = "type")]
    pub field_type: FieldType,
    /// The allowed values of a `choice` field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// The kinds of item the field applies to; all kinds when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kinds: Vec<Kind>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

named_enum! {
    /// The type of a custom metadata field.
    pub enum FieldType {
        /// A string.
        Text = "text",
        /// A JSON number.
        Number = "number",
        /// A calendar date, `YYYY-MM-DD`.
        Date = "date",
        /// One of the field's `choices`.
        Choice = "choice",
        /// A list of strings.
        Tags = "tags",
    }
}

impl FieldDefinition {
    /// Whether the field applies to items of `kind`.
    #[must_use]
    pub fn applies_to(&self, kind: &Kind) -> bool {
        self.kinds.is_empty() || self.kinds.contains(kind)
    }

    /// Whether `value` suits this field. Values of unknown field types are
    /// accepted.
    #[must_use]
    pub fn accepts(&self, value: &Value) -> bool {
        match (&self.field_type, value) {
            (FieldType::Text, Value::String(_))
            | (FieldType::Number, Value::Number(_))
            | (FieldType::Unknown(_), _) => true,
            (FieldType::Date, Value::String(text)) => is_date(text),
            (FieldType::Choice, Value::String(text)) => self.choices.contains(text),
            (FieldType::Tags, Value::Array(tags)) => tags.iter().all(Value::is_string),
            _ => false,
        }
    }
}

/// Whether `text` is a calendar date, `YYYY-MM-DD`.
#[must_use]
pub fn is_date(text: &str) -> bool {
    crate::ids::Timestamp::new(format!("{text}T00:00:00Z")).is_valid() && text.len() == 10
}

/// A manifest read from a file, and how its version compared.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedManifest {
    /// The manifest.
    pub manifest: LibraryManifest,
    /// How the file's version compared.
    pub status: VersionStatus,
}

impl LibraryManifest {
    /// A new, empty manifest.
    #[must_use]
    pub fn new(id: ItemId, name: impl Into<String>) -> Self {
        Self {
            version: MANIFEST_VERSION,
            id,
            name: name.into(),
            fields: Vec::new(),
            themes: LibraryThemes::default(),
            saved_filters: Vec::new(),
            languages: Vec::new(),
            shared: false,
            versions_to_keep: DEFAULT_VERSIONS_TO_KEEP,
            require_contributor_name: false,
            extra: Extra::new(),
        }
    }

    /// The field with this key.
    #[must_use]
    pub fn field(&self, key: &MetadataKey) -> Option<&FieldDefinition> {
        self.fields.iter().find(|field| &field.key == key)
    }

    /// Reads a manifest, migrating it in memory if it is older.
    pub fn from_slice(bytes: &[u8]) -> Result<LoadedManifest, LoadError> {
        let mut doc: Map<String, Value> = read_object(bytes, MANIFEST_FORMAT)?;
        let status = migrate(&mut doc, MANIFEST_MIGRATIONS, MANIFEST_VERSION)?;
        doc.remove("format");
        match (typed::<Self>("", Value::Object(doc)), status) {
            (Ok(manifest), status) => Ok(LoadedManifest { manifest, status }),
            (Err(_), VersionStatus::Newer { version }) => Err(LoadError::TooNew { version }),
            (Err(error), _) => Err(error),
        }
    }

    /// The manifest in canonical form.
    #[must_use]
    pub fn to_canonical_string(&self) -> String {
        #[derive(Serialize)]
        struct Out<'a> {
            format: &'static str,
            #[serde(flatten)]
            manifest: &'a LibraryManifest,
        }
        to_canonical(&Out {
            format: MANIFEST_FORMAT,
            manifest: self,
        })
    }

    /// The manifest in canonical form, as bytes to write.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        self.to_canonical_string().into_bytes()
    }
}
