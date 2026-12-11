//! Metadata keys importers write, under the `opal.import` namespace.
//!
//! Source fields that have no core field are kept here rather than lost.
//! Every value is a string unless noted. `docs/format/importers.md` lists
//! which formats set which keys.

/// The format the item came from: a [`crate::Format::name`].
pub const SOURCE: &str = "opal.import:source";
/// The item's id in its source, such as an OpenLP song number.
pub const SOURCE_ID: &str = "opal.import:source-id";
/// A key that could not be read as a key, as written.
pub const KEY: &str = "opal.import:key";
/// A CCLI number that was not only digits, as written.
pub const CCLI: &str = "opal.import:ccli";
/// A tempo that was not beats per minute (such as "Moderately"), as written.
pub const TEMPO: &str = "opal.import:tempo";
/// The time signature, such as `3/4`.
pub const TIME: &str = "opal.import:time";
/// The capo fret.
pub const CAPO: &str = "opal.import:capo";
/// When the song was released or written (a year or date, as written).
pub const RELEASED: &str = "opal.import:released";
/// The publisher, or SongSelect's administrator.
pub const PUBLISHER: &str = "opal.import:publisher";
/// Arrangers' names (a list).
pub const ARRANGERS: &str = "opal.import:arrangers";
/// Performing artists (ChordPro; a list).
pub const ARTIST: &str = "opal.import:artist";
/// The album (ChordPro).
pub const ALBUM: &str = "opal.import:album";
/// Search keywords (OpenLyrics).
pub const KEYWORDS: &str = "opal.import:keywords";
/// The theme the source used, by name. An OpenLP data folder's themes are
/// imported as Opal themes, but songs are not set to use them: whether OpenLP
/// used a song's theme depended on its settings.
pub const THEME: &str = "opal.import:theme";
/// When the source says the item was created, as written (no time zone).
pub const CREATED: &str = "opal.import:created";
/// When the source says the item was last changed, as written.
pub const MODIFIED: &str = "opal.import:modified";
/// Credits under custom slides (OpenLP).
pub const CREDITS: &str = "opal.import:credits";
/// Media files a song plays, as a list of
/// `{"asset": "blake3:…", "name": …, "type": …}` objects.
pub const MEDIA: &str = "opal.import:media";
/// The folder an OpenLP image, media or presentation was in
/// (`Easter/Banners`).
pub const FOLDER: &str = "opal.import:folder";
/// Anything else the source had, as an object of names to strings (or
/// lists of strings).
pub const OTHER: &str = "opal.import:other";
