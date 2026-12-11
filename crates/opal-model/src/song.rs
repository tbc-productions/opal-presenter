//! The well-known fields of a song (`core` of a `song` item).

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::music::{InvalidMusic, Key};
use crate::names::named_enum;

/// A song's `core`: the fields Opal and CCLI reporting understand.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongCore {
    /// Other titles people know the song by.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternate_titles: Vec<String>,
    /// Writers, composers and translators.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<Author>,
    /// The copyright line, as it should be shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyright: Option<String>,
    /// The CCLI song number (digits only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ccli: Option<String>,
    /// The key the chords are written in, such as `G` or `F#m`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Beats per minute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tempo: Option<f64>,
    /// Other keys and tempos the song is played in, such as lower for an
    /// evening service; `key` and `tempo` are the main ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_keys: Vec<KeyTempo>,
    /// Hymn books and other song collections the song appears in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub songbooks: Vec<Songbook>,
    /// Themes for finding the song, such as "Grace".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<String>,
    /// Sound files that go with the song: a backing track, a guide or a
    /// rehearsal recording. The operator plays one when the song is live.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A sound file that goes with a song.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// The file, in the library's assets. It must also be in the item's
    /// `assets`.
    pub asset: crate::ids::AssetRef,
    /// What it is, such as "Backing track". Optional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// How loud, from 0 (silent) to 1 (as recorded).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<f64>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl SongCore {
    /// The song's key, if it has one. An error if `key` is not a key.
    pub fn parsed_key(&self) -> Option<Result<Key, InvalidMusic>> {
        self.key.as_deref().map(Key::parse)
    }
}

/// A person who wrote, composed or translated a song.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Author {
    /// Their name, as it should be shown.
    pub name: String,
    /// What they did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<AuthorRole>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

named_enum! {
    /// What an [`Author`] did.
    pub enum AuthorRole {
        /// Wrote the words.
        Words = "words",
        /// Wrote the music.
        Music = "music",
        /// Wrote both.
        WordsAndMusic = "words-and-music",
        /// Translated the words.
        Translation = "translation",
    }
}

/// A key and tempo a song is also played in, with what it is for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KeyTempo {
    /// The key, such as `E♭` written `Eb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Beats per minute.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tempo: Option<f64>,
    /// When it is used, such as "Evening service".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// An entry in a hymn book or other collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Songbook {
    /// The book's name.
    pub name: String,
    /// The song's number or entry in it, such as `103` or `12a`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}
