//! The item envelope shared by every kind, and reading and writing `.opal`
//! files.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Extra;
use crate::asset::AssetEntry;
use crate::canonical::to_canonical;
use crate::error::{LoadError, pointer};
use crate::ids::{AssetRef, ItemId, MetadataKey, StyleId, Timestamp};
use crate::lyrics::LyricContent;
use crate::migrate::{ITEM_MIGRATIONS, VersionStatus, migrate, read_object};
use crate::names::named_enum;
use crate::song::SongCore;
use crate::style::{StyleContent, StyleFallback};
use crate::theme::{ThemeContent, ThemeOverrides};

/// The `format` of item files.
pub const ITEM_FORMAT: &str = "opal-item";

/// The item format version this version of Opal writes.
pub const ITEM_VERSION: u32 = 1;

named_enum! {
    /// What an item is.
    pub enum Kind {
        /// A song with sections, variations, chords and translations.
        Song = "song",
        /// Custom slides: like a song without musical fields.
        Slides = "slides",
        /// An image, video or audio file. Not modelled until M5.
        Media = "media",
        /// A PDF, PowerPoint or Keynote file. Not modelled until M6.
        Presentation = "presentation",
        /// A layered theme.
        Theme = "theme",
        /// A reusable text style.
        Style = "style",
        /// A service order. Not modelled until M4.
        Service = "service",
        /// A countdown or clock.
        Countdown = "countdown",
        /// A web page. Not modelled until M6.
        Web = "web",
        /// A camera or capture input. Not modelled until M5.
        Camera = "camera",
        /// Library items shown one after another, going round again.
        Loop = "loop",
    }
}

/// A library item.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// The format version. [`ITEM_VERSION`] after loading, unless the file
    /// was newer ([`VersionStatus::Newer`]).
    pub version: u32,
    /// Stable identity across renames, moves and copies.
    pub id: ItemId,
    /// The display title. A style's title is its name.
    pub title: String,
    /// When the item was created.
    pub created: Option<Timestamp>,
    /// When the item was last changed.
    pub modified: Option<Timestamp>,
    /// Marked as a favourite, to find it quickly.
    pub favourite: bool,
    /// Notes for the people running the service or playing it, such as "Key
    /// change before the last chorus". Never shown to the audience.
    pub notes: Option<String>,
    /// Words to group and find items by, such as "Christmas". The Media and
    /// Presentations tabs filter by them.
    pub tags: Vec<String>,
    /// Custom metadata, by namespaced key.
    pub metadata: BTreeMap<MetadataKey, Value>,
    /// The kind and its `core` and `content`.
    pub body: Body,
    /// The theme the item uses.
    pub theme: Option<ThemeRef>,
    /// Snapshots of the styles the item uses, by style id.
    pub style_fallbacks: BTreeMap<StyleId, StyleFallback>,
    /// Every file the item uses, each once, with where it is.
    pub assets: Vec<AssetEntry>,
    /// Who wrote this version and when, and where it was copied from.
    /// Absent on items saved before Opal recorded it.
    pub history: Option<crate::versions::ItemHistory>,
    /// Envelope fields this version of Opal does not know.
    pub extra: Extra,
}

/// An item's kind with its typed `core` and `content`.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    /// A song.
    Song {
        /// Authors, key, CCLI number and so on.
        core: SongCore,
        /// Sections, variations and translations.
        content: LyricContent,
    },
    /// Custom slides.
    Slides {
        /// No fields are defined yet; anything here is kept.
        core: Extra,
        /// Sections, variations and translations.
        content: LyricContent,
    },
    /// A reusable style.
    Style {
        /// No fields are defined yet; anything here is kept.
        core: Extra,
        /// The style's marks.
        content: StyleContent,
    },
    /// A theme.
    Theme {
        /// No fields are defined yet; anything here is kept.
        core: Extra,
        /// Layers, masters, aspect layouts, fonts and style overrides.
        content: Box<ThemeContent>,
    },
    /// A service: its running order.
    Service {
        /// When it is.
        core: crate::service::ServiceCore,
        /// Its themes and entries.
        content: crate::service::ServiceContent,
    },
    /// A countdown or clock.
    Countdown {
        /// No fields are defined yet; anything here is kept.
        core: Extra,
        /// What it counts, and the words around the time.
        content: crate::countdown::CountdownContent,
    },
    /// A picture, video or sound file.
    Media {
        /// No fields are defined yet; anything here is kept.
        core: Extra,
        /// The file and how to play it.
        content: crate::media::MediaContent,
    },
    /// A live feed: a camera or capture device, or a network stream.
    Camera {
        /// No fields are defined yet; anything here is kept.
        core: Extra,
        /// The device or stream.
        content: crate::media::CameraContent,
    },
    /// A PDF, PowerPoint, Keynote or Impress file.
    Presentation {
        /// No fields are defined yet; anything here is kept.
        core: Extra,
        /// The file and how it is shown.
        content: crate::presentation::PresentationContent,
    },
    /// A web page.
    Web {
        /// No fields are defined yet; anything here is kept.
        core: Extra,
        /// The page's address.
        content: crate::presentation::WebContent,
    },
    /// A loop of library items.
    Loop {
        /// No fields are defined yet; anything here is kept.
        core: Extra,
        /// Its items, their times and transitions, and its rounds.
        content: crate::loops::LoopContent,
    },
    /// A kind this version does not model yet (or does not know at all).
    /// It loads and saves without loss.
    Opaque {
        /// The kind.
        kind: Kind,
        /// The `core`, as written.
        core: Extra,
        /// The `content`, as written.
        content: Extra,
    },
}

impl Body {
    /// The kind.
    #[must_use]
    pub fn kind(&self) -> Kind {
        match self {
            Self::Song { .. } => Kind::Song,
            Self::Slides { .. } => Kind::Slides,
            Self::Style { .. } => Kind::Style,
            Self::Theme { .. } => Kind::Theme,
            Self::Service { .. } => Kind::Service,
            Self::Countdown { .. } => Kind::Countdown,
            Self::Media { .. } => Kind::Media,
            Self::Camera { .. } => Kind::Camera,
            Self::Presentation { .. } => Kind::Presentation,
            Self::Web { .. } => Kind::Web,
            Self::Loop { .. } => Kind::Loop,
            Self::Opaque { kind, .. } => kind.clone(),
        }
    }

    /// The sections, variations and translations of a song or slides item.
    #[must_use]
    pub const fn lyrics(&self) -> Option<&LyricContent> {
        match self {
            Self::Song { content, .. } | Self::Slides { content, .. } => Some(content),
            _ => None,
        }
    }

    /// The same, to change.
    pub const fn lyrics_mut(&mut self) -> Option<&mut LyricContent> {
        match self {
            Self::Song { content, .. } | Self::Slides { content, .. } => Some(content),
            _ => None,
        }
    }

    /// A service's content.
    #[must_use]
    pub const fn service(&self) -> Option<&crate::service::ServiceContent> {
        match self {
            Self::Service { content, .. } => Some(content),
            _ => None,
        }
    }

    /// A loop's content.
    #[must_use]
    pub const fn looped(&self) -> Option<&crate::loops::LoopContent> {
        match self {
            Self::Loop { content, .. } => Some(content),
            _ => None,
        }
    }

    /// A theme's content.
    #[must_use]
    pub const fn theme(&self) -> Option<&ThemeContent> {
        match self {
            Self::Theme { content, .. } => Some(content),
            _ => None,
        }
    }

    /// A song's core fields.
    #[must_use]
    pub const fn song_core(&self) -> Option<&SongCore> {
        match self {
            Self::Song { core, .. } => Some(core),
            _ => None,
        }
    }
}

/// The theme an item uses, and its changes to it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ThemeRef {
    /// The theme item's id.
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<ItemId>,
    /// The item's changes to the theme: for the whole item, a section or
    /// one slide.
    #[serde(default, skip_serializing_if = "ThemeOverrides::is_empty")]
    pub overrides: ThemeOverrides,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// An item read from a file, and how its version compared.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedItem {
    /// The item, migrated to the current version if it was older.
    pub item: Item,
    /// How the file's version compared.
    pub status: VersionStatus,
}

impl LoadedItem {
    /// Whether the item must not be saved by this version of Opal.
    #[must_use]
    pub const fn is_read_only(&self) -> bool {
        self.status.is_read_only()
    }
}

impl Item {
    /// A new item at the current version with nothing but an id, a title and
    /// a body.
    #[must_use]
    pub fn new(id: ItemId, title: impl Into<String>, body: Body) -> Self {
        Self {
            version: ITEM_VERSION,
            id,
            title: title.into(),
            created: None,
            modified: None,
            favourite: false,
            notes: None,
            tags: Vec::new(),
            metadata: BTreeMap::new(),
            body,
            theme: None,
            style_fallbacks: BTreeMap::new(),
            assets: Vec::new(),
            history: None,
            extra: Extra::new(),
        }
    }

    /// The kind.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.body.kind()
    }

    /// Reads an item file, migrating it in memory if it is older. Input need
    /// not be canonical.
    pub fn from_slice(bytes: &[u8]) -> Result<LoadedItem, LoadError> {
        let mut doc = read_object(bytes, ITEM_FORMAT)?;
        let status = migrate(&mut doc, ITEM_MIGRATIONS, ITEM_VERSION)?;
        match (Self::from_object(doc), status) {
            (Ok(item), status) => Ok(LoadedItem { item, status }),
            (Err(_), VersionStatus::Newer { version }) => Err(LoadError::TooNew { version }),
            (Err(error), _) => Err(error),
        }
    }

    /// Reads an item from an already parsed and migrated JSON object.
    fn from_object(doc: Map<String, Value>) -> Result<Self, LoadError> {
        let raw: ItemIn = typed("", Value::Object(doc))?;
        let core = object("/core", raw.core)?;
        let content = object("/content", raw.content)?;
        let body = match &raw.kind {
            Kind::Song => Body::Song {
                core: typed("/core", Value::Object(core))?,
                content: typed("/content", Value::Object(content))?,
            },
            Kind::Slides => Body::Slides {
                core,
                content: typed("/content", Value::Object(content))?,
            },
            Kind::Style => Body::Style {
                core,
                content: typed("/content", Value::Object(content))?,
            },
            Kind::Theme => Body::Theme {
                core,
                content: typed("/content", Value::Object(content))?,
            },
            Kind::Service => Body::Service {
                core: typed("/core", Value::Object(core))?,
                content: typed("/content", Value::Object(content))?,
            },
            Kind::Countdown => Body::Countdown {
                core,
                content: typed("/content", Value::Object(content))?,
            },
            Kind::Media => Body::Media {
                core,
                content: typed("/content", Value::Object(content))?,
            },
            Kind::Camera => Body::Camera {
                core,
                content: typed("/content", Value::Object(content))?,
            },
            Kind::Presentation => Body::Presentation {
                core,
                content: typed("/content", Value::Object(content))?,
            },
            Kind::Web => Body::Web {
                core,
                content: typed("/content", Value::Object(content))?,
            },
            Kind::Loop => Body::Loop {
                core,
                content: typed("/content", Value::Object(content))?,
            },
            other @ Kind::Unknown(_) => Body::Opaque {
                kind: other.clone(),
                core,
                content,
            },
        };
        Ok(Self {
            version: raw.version,
            id: raw.id,
            title: raw.title,
            created: raw.created,
            modified: raw.modified,
            favourite: raw.favourite,
            notes: raw.notes.filter(|notes| !notes.trim().is_empty()),
            tags: raw.tags,
            metadata: raw.metadata,
            body,
            theme: raw.theme,
            style_fallbacks: raw.style_fallbacks,
            assets: raw.assets,
            history: raw.history,
            extra: raw.extra,
        })
    }

    /// The references (`blake3:<hash>`) of the files the item uses, in
    /// the order of `assets`.
    #[must_use]
    pub fn asset_refs(&self) -> Vec<AssetRef> {
        self.assets.iter().map(AssetEntry::asset).collect()
    }

    /// Whether the item lists `asset` in `assets`.
    #[must_use]
    pub fn uses_asset(&self, asset: &AssetRef) -> bool {
        asset
            .hash()
            .is_some_and(|hash| self.assets.iter().any(|entry| entry.blake3 == hash))
    }

    /// Where the item last saw `asset`, relative to the library folder.
    #[must_use]
    pub fn asset_path(&self, asset: &AssetRef) -> Option<&str> {
        let hash = asset.hash()?;
        self.assets
            .iter()
            .find(|entry| entry.blake3 == hash)
            .map(|entry| entry.path.as_str())
            .filter(|path| !path.is_empty())
    }

    /// Lists `asset` in `assets` if it is not there yet. Its path is left
    /// for the library to fill in when it saves the item.
    pub fn add_asset(&mut self, asset: &AssetRef) {
        if !self.uses_asset(asset) {
            self.assets.push(AssetEntry::new(asset, String::new()));
        }
    }

    /// Lists `asset` at `path`, or sets the path of an entry already
    /// listed.
    pub fn add_asset_at(&mut self, asset: &AssetRef, path: &str) {
        let hash = asset.hash().unwrap_or(asset.as_str());
        if let Some(entry) = self.assets.iter_mut().find(|entry| entry.blake3 == hash) {
            path.clone_into(&mut entry.path);
        } else {
            self.assets.push(AssetEntry::new(asset, path));
        }
    }

    /// Makes `assets` list exactly `used`, in that order, keeping what was
    /// known of the files listed before.
    pub fn set_assets(&mut self, used: &[AssetRef]) {
        let before = std::mem::take(&mut self.assets);
        for asset in used {
            let hash = asset.hash().unwrap_or(asset.as_str());
            if self.assets.iter().any(|entry| entry.blake3 == hash) {
                continue;
            }
            match before.iter().find(|entry| entry.blake3 == hash) {
                Some(entry) => self.assets.push(entry.clone()),
                None => self.assets.push(AssetEntry::new(asset, String::new())),
            }
        }
    }

    /// The item in canonical form (see [`crate::canonical`]).
    #[must_use]
    pub fn to_canonical_string(&self) -> String {
        let (core, content) = match &self.body {
            Body::Song { core, content } => (CoreOut::Song(core), ContentOut::Lyrics(content)),
            Body::Slides { core, content } => (CoreOut::Map(core), ContentOut::Lyrics(content)),
            Body::Style { core, content } => (CoreOut::Map(core), ContentOut::Style(content)),
            Body::Theme { core, content } => (CoreOut::Map(core), ContentOut::Theme(content)),
            Body::Service { core, content } => {
                (CoreOut::Service(core), ContentOut::Service(content))
            }
            Body::Countdown { core, content } => {
                (CoreOut::Map(core), ContentOut::Countdown(content))
            }
            Body::Media { core, content } => (CoreOut::Map(core), ContentOut::Media(content)),
            Body::Camera { core, content } => (CoreOut::Map(core), ContentOut::Camera(content)),
            Body::Presentation { core, content } => {
                (CoreOut::Map(core), ContentOut::Presentation(content))
            }
            Body::Web { core, content } => (CoreOut::Map(core), ContentOut::Web(content)),
            Body::Loop { core, content } => (CoreOut::Map(core), ContentOut::Loop(content)),
            Body::Opaque { core, content, .. } => (CoreOut::Map(core), ContentOut::Map(content)),
        };
        to_canonical(&ItemOut {
            format: ITEM_FORMAT,
            version: self.version,
            id: &self.id,
            kind: self.kind(),
            title: &self.title,
            created: self.created.as_ref(),
            modified: self.modified.as_ref(),
            favourite: self.favourite,
            notes: self.notes.as_deref(),
            tags: &self.tags,
            core,
            metadata: &self.metadata,
            content,
            theme: self.theme.as_ref(),
            style_fallbacks: &self.style_fallbacks,
            assets: &self.assets,
            history: self.history.as_ref(),
            extra: &self.extra,
        })
    }

    /// The item in canonical form, as bytes to write.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        self.to_canonical_string().into_bytes()
    }

    /// The styles the item's runs use, or `None` for kinds whose content
    /// this version does not model (their fallbacks must be kept as they
    /// are).
    #[must_use]
    pub fn styles_used(&self) -> Option<BTreeSet<StyleId>> {
        match &self.body {
            Body::Song { content, .. } | Body::Slides { content, .. } => {
                Some(content.styles_used())
            }
            // A service's snapshots carry their own fallbacks.
            Body::Style { .. }
            | Body::Service { .. }
            | Body::Countdown { .. }
            | Body::Media { .. }
            | Body::Camera { .. }
            | Body::Presentation { .. }
            | Body::Web { .. }
            | Body::Loop { .. } => Some(BTreeSet::new()),
            Body::Theme { content, .. } => Some(content.style_overrides.keys().copied().collect()),
            Body::Opaque { .. } => None,
        }
    }
}

/// Tags as they are kept: trimmed, without empty ones, and each once
/// (ignoring case; the first spelling wins), in the order given.
#[must_use]
pub fn normalise_tags<I, S>(tags: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut kept: Vec<String> = Vec::new();
    for tag in tags {
        let tag = tag
            .as_ref()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !tag.is_empty() && !kept.iter().any(|k| k.to_lowercase() == tag.to_lowercase()) {
            kept.push(tag);
        }
    }
    kept
}

/// Deserialises `value` as `T`, reporting where it went wrong.
pub(crate) fn typed<T: DeserializeOwned>(prefix: &str, value: Value) -> Result<T, LoadError> {
    serde_path_to_error::deserialize(value)
        .map_err(|error| LoadError::invalid(pointer(prefix, error.path()), error.inner()))
}

fn object(path: &str, value: Value) -> Result<Extra, LoadError> {
    match value {
        Value::Null => Ok(Extra::new()),
        Value::Object(map) => Ok(map),
        _ => Err(LoadError::Invalid {
            path: path.to_owned(),
            problem: "expected an object".into(),
        }),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemIn {
    #[allow(dead_code)] // Checked before this is read; kept out of `extra`.
    format: String,
    version: u32,
    id: ItemId,
    kind: Kind,
    #[serde(default)]
    title: String,
    #[serde(default)]
    created: Option<Timestamp>,
    #[serde(default)]
    modified: Option<Timestamp>,
    #[serde(default)]
    favourite: bool,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    core: Value,
    #[serde(default)]
    metadata: BTreeMap<MetadataKey, Value>,
    #[serde(default)]
    content: Value,
    #[serde(default)]
    theme: Option<ThemeRef>,
    #[serde(default)]
    style_fallbacks: BTreeMap<StyleId, StyleFallback>,
    #[serde(default)]
    assets: Vec<AssetEntry>,
    #[serde(default)]
    history: Option<crate::versions::ItemHistory>,
    #[serde(flatten)]
    extra: Extra,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ItemOut<'a> {
    format: &'static str,
    version: u32,
    id: &'a ItemId,
    kind: Kind,
    title: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    created: Option<&'a Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modified: Option<&'a Timestamp>,
    #[serde(skip_serializing_if = "is_false")]
    favourite: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<&'a str>,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    tags: &'a [String],
    core: CoreOut<'a>,
    metadata: &'a BTreeMap<MetadataKey, Value>,
    content: ContentOut<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    theme: Option<&'a ThemeRef>,
    style_fallbacks: &'a BTreeMap<StyleId, StyleFallback>,
    assets: &'a [AssetEntry],
    #[serde(skip_serializing_if = "Option::is_none")]
    history: Option<&'a crate::versions::ItemHistory>,
    #[serde(flatten)]
    extra: &'a Extra,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
const fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Serialize)]
#[serde(untagged)]
enum CoreOut<'a> {
    Song(&'a SongCore),
    Service(&'a crate::service::ServiceCore),
    Map(&'a Extra),
}

#[derive(Serialize)]
#[serde(untagged)]
enum ContentOut<'a> {
    Lyrics(&'a LyricContent),
    Style(&'a StyleContent),
    Theme(&'a ThemeContent),
    Service(&'a crate::service::ServiceContent),
    Countdown(&'a crate::countdown::CountdownContent),
    Media(&'a crate::media::MediaContent),
    Camera(&'a crate::media::CameraContent),
    Presentation(&'a crate::presentation::PresentationContent),
    Web(&'a crate::presentation::WebContent),
    Loop(&'a crate::loops::LoopContent),
    Map(&'a Extra),
}
