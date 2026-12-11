//! Pure data types for library items, variations, themes and services. No
//! IO apart from reading and writing bytes.
//!
//! The format is specified in `docs/format/library-item.md`, with a JSON
//! Schema in `schemas/opal-item.v1.schema.json`. In short:
//!
//! - [`Item`] is the envelope every `.opal` file shares. Its [`Body`] is typed
//!   for songs, slides and styles; other kinds are kept as written
//!   ([`Body::Opaque`]) until their milestones.
//! - [`Item::from_slice`] reads a file of any version, migrating older ones in
//!   memory ([`migrate`]) and reporting newer ones so they can be opened
//!   read-only. [`Item::to_canonical_bytes`] writes the canonical form
//!   ([`canonical`]): loading and saving a canonical file gives the same
//!   bytes.
//! - Every object keeps the fields it does not know in an `extra` map and
//!   writes them back.
//! - [`validate::validate_item`] lists what is wrong with an item as typed
//!   problems with Fluent messages (`i18n/en-AU/library.ftl`).
//! - [`Item::resolve`] turns a song or slides item, a variation and languages
//!   into the slides to show, transposing chords ([`music`]).
//! - [`style::resolve_marks`] works out a run's formatting from its style,
//!   the theme and the item's fallbacks, and says where each property came
//!   from; [`style::refresh_style_fallbacks`] updates the snapshots before a
//!   save.
//! - [`theme`] is the layered theme model (`kind: theme`): layers,
//!   masters, constraint layout, per-aspect layouts and items' changes,
//!   with [`theme::lay_out`] placing it on a canvas.
//! - [`slug::slug`] makes readable file names from titles.
//!
//! ```
//! use opal_model::{Item, VariationId};
//!
//! let file = include_bytes!("../../../schemas/examples/amazing-grace.opal");
//! let loaded = Item::from_slice(file).unwrap();
//! assert_eq!(loaded.item.to_canonical_bytes(), file);
//!
//! let youth = loaded.item.resolve(Some(&VariationId::from("youth")), None).unwrap();
//! assert_eq!(youth.key.unwrap().to_string(), "A");
//! ```

pub mod asset;
pub mod canonical;
pub mod countdown;
pub mod cover;
pub mod error;
pub mod ids;
pub mod item;
pub mod loops;
pub mod lyrics;
pub mod manifest;
pub mod media;
pub mod migrate;
pub mod music;
mod names;
pub mod presentation;
pub mod real_path;
pub mod resolve;
pub mod service;
pub mod slug;
pub mod song;
pub mod style;
pub mod text;
pub mod theme;
pub mod validate;
pub mod versions;

/// Fields a reader does not recognise, kept in order to be written back.
/// Written after the known fields, in code point order.
pub type Extra = serde_json::Map<String, serde_json::Value>;

pub use asset::AssetEntry;
pub use error::LoadError;
pub use ids::{
    AssetRef, ItemId, LanguageTag, MetadataKey, SectionId, StyleId, Timestamp, VariationId,
};
pub use item::{Body, ITEM_FORMAT, ITEM_VERSION, Item, Kind, LoadedItem, ThemeRef, normalise_tags};
pub use lyrics::{
    LyricContent, Section, SectionText, SectionType, Slide, TransposeProblem, TypedOrder,
    Variation, format_order, jump_key, order_tag, parse_order, transpose_song, transpose_variation,
};
pub use manifest::{
    CustomLanguage, FieldDefinition, FieldType, LibraryManifest, LoadedManifest, SavedFilter,
};
pub use migrate::VersionStatus;
pub use music::{Chord, Key, Notation, Transposition};
pub use resolve::{LanguageChoice, ResolvedSlide, ResolvedText, ResolvedVariation, TextSource};
pub use song::{Author, AuthorRole, KeyTempo, SongCore, Songbook};
pub use style::{StyleContent, StyleDefinition, StyleFallback};
pub use text::{Line, MarkProperty, Marks, Run, RunBody};
pub use validate::{Issue, Problem, Severity};
pub use versions::{Copied, ItemHistory, VersionHash, arrangement_hash, version_hash};
