//! Checking items and manifests.
//!
//! Loading accepts anything with the right shape, so a file with a mistake
//! still opens. Validation then lists what is wrong as [`Issue`]s, each with
//! a JSON Pointer to the value, a [`Severity`] and a typed [`Problem`]. The
//! interface shows a problem with its Fluent message
//! ([`Problem::fluent_id`], in `i18n/en-AU/library.ftl`) and
//! [`Problem::fluent_args`]; `Display` gives English for logs and
//! assistants.
//!
//! Errors mean the file breaks a rule of the format; Opal should not write
//! such a file. Warnings are worth showing but harmless (an unrecognised
//! chord is shown as written).

use std::collections::BTreeSet;

use crate::error::escape_pointer;
use crate::ids::{AssetRef, LanguageTag, SectionId};
use crate::item::{Body, Item};
use crate::lyrics::{LyricContent, Slide, Variation};
use crate::manifest::{FieldType, LibraryManifest};
use crate::music::{Chord, Key};
use crate::song::SongCore;
use crate::text::{Line, Marks, RunBody};

/// How serious an [`Issue`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// Worth showing, but the file is valid.
    Warning,
    /// The file breaks a rule of the format.
    Error,
}

/// A problem found by validation, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// A JSON Pointer to the value, such as `/content/sections/1/id`.
    pub path: String,
    /// What is wrong.
    pub problem: Problem,
}

impl Issue {
    /// How serious it is.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.problem.severity()
    }

    /// Whether it is an error rather than a warning.
    #[must_use]
    pub const fn is_error(&self) -> bool {
        matches!(self.severity(), Severity::Error)
    }
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {}",
            if self.path.is_empty() {
                "/"
            } else {
                &self.path
            },
            self.problem
        )
    }
}

/// Whether any of `issues` is an error.
#[must_use]
pub fn has_errors(issues: &[Issue]) -> bool {
    issues.iter().any(Issue::is_error)
}

macro_rules! problems {
    ($(
        $(#[$doc:meta])*
        $variant:ident { $($field:ident : $ty:ty),* } = $id:literal, $severity:ident, $message:literal;
    )+) => {
        /// What validation found wrong.
        #[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
        #[allow(missing_docs)] // Fields are described by the variant.
        pub enum Problem {
            $( $(#[$doc])* #[error($message)] $variant { $($field: $ty),* }, )+
        }

        impl Problem {
            /// Every Fluent message problems use, with their variables.
            pub const FLUENT_IDS: &'static [(&'static str, &'static [&'static str])] =
                &[$( ($id, &[$(stringify!($field)),*]) ),+];

            /// The Fluent message shown to users.
            #[must_use]
            pub const fn fluent_id(&self) -> &'static str {
                match self { $( Self::$variant { .. } => $id, )+ }
            }

            /// How serious the problem is.
            #[must_use]
            pub const fn severity(&self) -> Severity {
                match self { $( Self::$variant { .. } => Severity::$severity, )+ }
            }

            /// The variables for the Fluent message, named as the fields
            /// are.
            #[must_use]
            pub fn fluent_args(&self) -> Vec<(&'static str, String)> {
                match self {
                    $( Self::$variant { $($field),* } => vec![$( (stringify!($field), $field.to_string()) ),*], )+
                }
            }
        }
    };
}

problems! {
    /// The title is empty.
    EmptyTitle {} = "library-problem-empty-title", Error, "the title is empty";
    /// A timestamp is not RFC 3339.
    InvalidTimestamp { value: String } = "library-problem-invalid-timestamp", Error,
        "`{value}` is not a date and time such as 2026-11-29T10:00:00+11:00";
    /// A metadata key is not namespaced.
    InvalidMetadataKey { key: String } = "library-problem-invalid-metadata-key", Error,
        "`{key}` is not a metadata key such as org.mychurch:campus";
    /// An asset reference is malformed.
    InvalidAssetRef { value: String } = "library-problem-invalid-asset-ref", Error,
        "`{value}` is not an asset reference (blake3: and 64 hex digits)";
    /// An asset is listed twice.
    DuplicateAsset { value: String } = "library-problem-duplicate-asset", Error,
        "the asset `{value}` is listed more than once";
    /// A file's `blake3` is not a hash.
    InvalidAssetHash { value: String } = "library-problem-invalid-asset-hash", Error,
        "`{value}` is not a BLAKE3 hash (64 lowercase hex digits)";
    /// A file's `path` is not a path inside the library.
    InvalidAssetPath { value: String } = "library-problem-invalid-asset-path", Error,
        "`{value}` is not a path inside the library";
    /// The kind is not one this version knows.
    UnknownKind { kind: String } = "library-problem-unknown-kind", Warning,
        "this version of Opal does not know items of kind `{kind}`";
    /// A run uses a style the item has no snapshot of.
    MissingStyleFallback { style: String } = "library-problem-missing-style-fallback", Warning,
        "the style {style} is used but the item has no snapshot of it";
    /// A colour is not `#RRGGBB` or `#RRGGBBAA`.
    InvalidColour { value: String } = "library-problem-invalid-colour", Error,
        "`{value}` is not a colour such as #F5C542";
    /// A size is not above zero.
    InvalidSize { value: String } = "library-problem-invalid-size", Error,
        "the size {value} is not a number above 0";
    /// A mark has a value this version does not know; it is ignored.
    UnknownMarkValue { mark: String, value: String } = "library-problem-unknown-mark-value", Warning,
        "`{value}` is not a value this version of Opal knows for the {mark} mark, so it is ignored";
    /// A mark's number is outside what it takes (a weight above 1000, a
    /// line height of 0); it is ignored.
    MarkOutOfRange { mark: String, value: String } = "library-problem-mark-out-of-range", Warning,
        "{value} is outside what the {mark} mark takes, so it is ignored";
    /// A break of a kind this version does not know; it is ignored.
    UnknownBreakKind { kind: String } = "library-problem-unknown-break-kind", Warning,
        "`{kind}` is not a kind of break this version of Opal knows, so it is ignored";
    /// An optional break at the start or end of a slide, or next to another.
    PointlessBreak {} = "library-problem-pointless-break", Warning,
        "an optional break at the start or end of a slide, or next to another break, does nothing";
    /// A line of runs has no runs.
    EmptyRuns {} = "library-problem-empty-runs", Error,
        "a line of runs has no runs";
    /// A run has both text and a chord.
    RunTextAndChord {} = "library-problem-run-text-and-chord", Error,
        "a run has both text and a chord";
    /// A chord run is empty.
    EmptyChord {} = "library-problem-empty-chord", Error, "a chord is empty";
    /// A chord could not be read; it is shown as written and not transposed.
    UnrecognisedChord { chord: String } = "library-problem-unrecognised-chord", Warning,
        "`{chord}` is not a chord Opal recognises, so it will not be transposed";
    /// Two service entries share an id.
    DuplicateEntryId { id: String } = "library-problem-duplicate-entry-id", Error,
        "more than one service entry has the id `{id}`";
    /// A service entry id has characters other than letters, digits, `-`
    /// and `_`.
    InvalidEntryId { id: String } = "library-problem-invalid-entry-id", Error,
        "`{id}` is not a service entry id (letters, digits, - and _)";
    /// A service entry names no item and carries no copy of one.
    EntryWithoutItem { id: String } = "library-problem-entry-without-item", Error,
        "service entry `{id}` names no item";
    /// A loop's item id has characters other than letters, digits, `-`
    /// and `_`.
    InvalidLoopItemId { id: String } = "library-problem-invalid-loop-item-id", Error,
        "`{id}` is not a loop item id (letters, digits, - and _)";
    /// Two of a loop's items have the same id.
    DuplicateLoopItemId { id: String } = "library-problem-duplicate-loop-item-id", Error,
        "more than one loop item has the id `{id}`";
    /// A passage entry names no Bible or reference.
    PassageWithoutReference { id: String } = "library-problem-passage-without-reference", Error,
        "service entry `{id}` names no Bible passage";
    /// A length, time or advance is negative or not a number.
    InvalidSeconds { value: String } = "library-problem-invalid-seconds", Error,
        "`{value}` is not a number of seconds";
    /// Media ends before it starts.
    EndBeforeStart { id: String } = "library-problem-end-before-start", Error,
        "service entry `{id}` ends before it starts";
    /// A service date or time is not written as `YYYY-MM-DD` or `HH:MM`.
    InvalidServiceWhen { value: String } = "library-problem-invalid-service-when", Warning,
        "`{value}` is not a date (YYYY-MM-DD) or time (HH:MM)";
    /// A countdown asks for both a time of day and a length.
    CountdownBoth {} = "library-problem-countdown-both", Error,
        "a countdown counts to a time (`until`) or for a length (`seconds`), not both";
    /// A countdown's time of day does not read.
    InvalidCountdownTime { value: String } = "library-problem-invalid-countdown-time", Error,
        "`{value}` is not a time of day (HH:MM)";
    /// A countdown's length is not between a second and a day.
    InvalidCountdownLength {} = "library-problem-invalid-countdown-length", Error,
        "a countdown's length must be more than 0 seconds and at most a day";
    /// A media file's type is not one this version knows.
    UnknownMediaType { value: String } = "library-problem-unknown-media-type", Warning,
        "`{value}` is not a media type this version knows (image, video, audio)";
    /// A media file's part to play is not a part of it.
    InvalidMediaTimes {} = "library-problem-invalid-media-times", Error,
        "a media file's `start` and `end` must be 0 or more, with `end` after `start`";
    /// A media file's volume is not between 0 and 1.
    InvalidVolume {} = "library-problem-invalid-volume", Error,
        "`volume` must be from 0 to 1";
    /// A live feed names neither a device nor a stream, or both.
    LiveFeedSource {} = "library-problem-live-feed-source", Error,
        "a live feed names a device (`device`) or a stream (`url`), not both or neither";
    /// A live feed's stream address is not one Opal can play.
    InvalidStreamUrl { value: String } = "library-problem-invalid-stream-url", Error,
        "`{value}` is not a stream address (srt, rtmp, rtsp or https)";
    /// A presentation's type is not one this version knows.
    UnknownPresentationType { value: String } = "library-problem-unknown-presentation-type", Warning,
        "`{value}` is not a presentation type this version knows (pdf, powerpoint, keynote, impress)";
    /// A web page's address is not one Opal can show.
    InvalidWebUrl { value: String } = "library-problem-invalid-web-url", Error,
        "`{value}` is not a web page address (https or http)";
    /// Two sections share an id.
    DuplicateSectionId { id: String } = "library-problem-duplicate-section-id", Error,
        "more than one section has the id `{id}`";
    /// A section id has characters other than letters, digits, `-` and `_`.
    InvalidSectionId { id: String } = "library-problem-invalid-section-id", Error,
        "`{id}` is not a section id (letters, digits, - and _)";
    /// A section type is not one this version knows.
    UnknownSectionType { section_type: String } = "library-problem-unknown-section-type", Warning,
        "`{section_type}` is not a section type this version of Opal knows";
    /// A section has no slides.
    EmptySection { id: String } = "library-problem-empty-section", Warning,
        "the section `{id}` has no slides";
    /// Two variations share an id.
    DuplicateVariationId { id: String } = "library-problem-duplicate-variation-id", Error,
        "more than one variation has the id `{id}`";
    /// A variation id has characters other than letters, digits, `-` and `_`.
    InvalidVariationId { id: String } = "library-problem-invalid-variation-id", Error,
        "`{id}` is not a variation id (letters, digits, - and _)";
    /// A variation has no name.
    EmptyVariationName { id: String } = "library-problem-empty-variation-name", Error,
        "the variation `{id}` has no name";
    /// A variation's order names a section that does not exist.
    UnknownSectionInOrder { variation: String, section: String } = "library-problem-unknown-section-in-order", Error,
        "the variation `{variation}` shows section `{section}`, which does not exist";
    /// A variation's order is empty, so it shows nothing.
    EmptyOrder { variation: String } = "library-problem-empty-order", Warning,
        "the variation `{variation}` shows no sections";
    /// A variation overrides a section that does not exist.
    UnknownSectionInOverride { variation: String, section: String } = "library-problem-unknown-section-in-override", Error,
        "the variation `{variation}` changes section `{section}`, which does not exist";
    /// A key is not a key.
    InvalidKey { value: String } = "library-problem-invalid-key", Error,
        "`{value}` is not a key such as G, F#m or Bb";
    /// A variation has a key but the song does not, so nothing can be
    /// transposed.
    VariationKeyWithoutSongKey { variation: String } = "library-problem-variation-key-without-song-key", Warning,
        "the variation `{variation}` has a key, but the song does not say what key it is in";
    /// A variation's key is major where the song's is minor, or the reverse.
    KeyModeMismatch { variation: String, key: String, song_key: String } = "library-problem-key-mode-mismatch", Warning,
        "the variation `{variation}` is in {key} but the song is in {song_key}";
    /// A language tag is malformed.
    InvalidLanguage { value: String } = "library-problem-invalid-language", Error,
        "`{value}` is not a language tag such as en or zh-Hant";
    /// A variation lists more than two languages.
    TooManyLanguages { variation: String, count: usize } = "library-problem-too-many-languages", Error,
        "the variation `{variation}` lists {count} languages; at most two can be shown";
    /// A variation lists a language twice.
    DuplicateLanguage { variation: String, language: String } = "library-problem-duplicate-language", Error,
        "the variation `{variation}` lists {language} twice";
    /// Two translations differ only in the case of their language tag.
    DuplicateTranslation { language: String } = "library-problem-duplicate-translation", Error,
        "there is more than one translation into {language}";
    /// A translation is of a section that does not exist.
    UnknownSectionInTranslation { language: String, section: String } = "library-problem-unknown-section-in-translation", Error,
        "the {language} translation has section `{section}`, which does not exist";
    /// A CCLI number has characters other than digits.
    InvalidCcli { value: String } = "library-problem-invalid-ccli", Error,
        "`{value}` is not a CCLI song number";
    /// A tempo is not above zero.
    InvalidTempo { value: String } = "library-problem-invalid-tempo", Error,
        "the tempo {value} is not a number above 0";
    /// An author has no name.
    EmptyAuthorName {} = "library-problem-empty-author-name", Error, "an author has no name";
    /// Two manifest fields share a key.
    DuplicateFieldKey { key: String } = "library-problem-duplicate-field-key", Error,
        "more than one field uses the key `{key}`";
    /// A choice field has no choices.
    ChoiceWithoutChoices { key: String } = "library-problem-choice-without-choices", Error,
        "the choice field `{key}` has no choices";
    /// A field has no label.
    EmptyFieldLabel { key: String } = "library-problem-empty-field-label", Warning,
        "the field `{key}` has no label";
    /// A field type is not one this version knows.
    UnknownFieldType { key: String, field_type: String } = "library-problem-unknown-field-type", Warning,
        "the field `{key}` has the type `{field_type}`, which this version of Opal does not know";
    /// A metadata value does not suit its field.
    MetadataTypeMismatch { key: String, expected: String } = "library-problem-metadata-type-mismatch", Error,
        "the value of `{key}` should be {expected}";
    /// A metadata field is set on a kind it is not for.
    MetadataNotForKind { key: String, kind: String } = "library-problem-metadata-not-for-kind", Warning,
        "the field `{key}` is not used for {kind} items";

    // Themes (`i18n/en-AU/theme.ftl`).

    /// Two layers of a theme share an id.
    DuplicateLayerId { id: String } = "theme-problem-duplicate-layer-id", Error,
        "more than one layer has the id `{id}`";
    /// A layer id has characters other than letters, digits, `-` and `_`.
    InvalidLayerId { id: String } = "theme-problem-invalid-layer-id", Error,
        "`{id}` is not a layer id (letters, digits, - and _)";
    /// A layer's type is not one this version knows; it is not drawn.
    UnknownLayerType { layer: String, layer_type: String } = "theme-problem-unknown-layer-type", Warning,
        "the layer `{layer}` has the type `{layer_type}`, which this version of Opal does not know, so it is not drawn";
    /// Two masters share an id.
    DuplicateMasterId { id: String } = "theme-problem-duplicate-master-id", Error,
        "more than one master has the id `{id}`";
    /// A master id has characters other than letters, digits, `-` and `_`.
    InvalidMasterId { id: String } = "theme-problem-invalid-master-id", Error,
        "`{id}` is not a master id (letters, digits, - and _)";
    /// A master has no name.
    EmptyMasterName { id: String } = "theme-problem-empty-master-name", Warning,
        "the master `{id}` has no name";
    /// A theme changes a layer it does not have.
    UnknownLayer { layer: String } = "theme-problem-unknown-layer", Error,
        "there is no layer `{layer}` here to change";
    /// An item changes a layer its theme does not have.
    UnknownThemeLayer { layer: String } = "theme-problem-unknown-theme-layer", Warning,
        "the theme has no layer `{layer}`, so this change does nothing";
    /// An item names a master its theme does not have.
    UnknownMaster { master: String } = "theme-problem-unknown-master", Warning,
        "the theme has no master `{master}`, so its usual master is used";
    /// A named value is not one this version knows; the default is used.
    UnknownThemeValue { property: String, value: String } = "theme-problem-unknown-value", Warning,
        "`{value}` is not something this version of Opal knows for {property}, so it is ignored";
    /// A number is outside the range its property allows.
    OutOfRange { property: String, value: String } = "theme-problem-out-of-range", Error,
        "{value} is out of range for {property}";
    /// An asset is used but missing from the item's `assets`.
    AssetNotListed { value: String } = "theme-problem-asset-not-listed", Error,
        "the asset `{value}` is used but not listed in the item's assets";
    /// An image or video layer has no file.
    MediaWithoutAsset { layer: String } = "theme-problem-media-without-asset", Warning,
        "the layer `{layer}` has no image or video";
    /// A text layer does not say what fills it.
    TextWithoutPlaceholder { layer: String } = "theme-problem-text-without-placeholder", Warning,
        "the text layer `{layer}` does not say what fills it";
    /// A layer that is not a group has layers inside it.
    ChildrenOutsideGroup { layer: String } = "theme-problem-children-outside-group", Warning,
        "the layer `{layer}` has layers inside it but is not a group, so they are not drawn";
    /// A font's licence does not allow embedding.
    FontNotEmbeddable { family: String } = "theme-problem-font-not-embeddable", Warning,
        "the font {family} does not allow embedding; check its licence before sending this theme to anyone";
    /// A font has no family name.
    EmptyFontFamily {} = "theme-problem-empty-font-family", Error, "a font has no family name";

    /// A gradient has fewer than two stops.
    GradientWithoutStops {} = "theme-problem-gradient-without-stops", Warning,
        "a gradient needs at least two colours";
    /// A slide override's key is not a slide index.
    InvalidSlideKey { key: String } = "theme-problem-invalid-slide-key", Error,
        "`{key}` is not a slide number (0, 1, 2…)";
    /// Theme changes for a section the item does not have.
    UnknownSectionInThemeOverride { section: String } = "theme-problem-unknown-section", Error,
        "the theme is changed for section `{section}`, which does not exist";
}

pub(crate) struct Checker {
    pub(crate) issues: Vec<Issue>,
}

impl Checker {
    pub(crate) fn push(&mut self, path: impl Into<String>, problem: Problem) {
        self.issues.push(Issue {
            path: path.into(),
            problem,
        });
    }
}

/// Checks an item on its own.
#[must_use]
pub fn validate_item(item: &Item) -> Vec<Issue> {
    let mut c = Checker { issues: Vec::new() };
    if item.title.trim().is_empty() {
        c.push("/title", Problem::EmptyTitle {});
    }
    for (name, value) in [("created", &item.created), ("modified", &item.modified)] {
        if let Some(value) = value
            && !value.is_valid()
        {
            c.push(
                format!("/{name}"),
                Problem::InvalidTimestamp {
                    value: value.to_string(),
                },
            );
        }
    }
    for key in item.metadata.keys() {
        if !key.is_valid() {
            c.push(
                format!("/metadata/{}", escape_pointer(key.as_str())),
                Problem::InvalidMetadataKey {
                    key: key.to_string(),
                },
            );
        }
    }
    check_assets(&mut c, &item.assets);
    let asset_refs = item.asset_refs();
    for (id, fallback) in &item.style_fallbacks {
        check_marks(&mut c, &format!("/styleFallbacks/{id}"), &fallback.marks);
    }
    if let Some(used) = item.styles_used() {
        for style in used {
            if !item.style_fallbacks.contains_key(&style) {
                c.push(
                    "/styleFallbacks",
                    Problem::MissingStyleFallback {
                        style: style.to_string(),
                    },
                );
            }
        }
    }
    if let Some(theme) = &item.theme {
        crate::theme::validate::check_overrides(&mut c, item, &theme.overrides);
    }
    match &item.body {
        Body::Song { core, content } => {
            check_tracks(&mut c, &core.tracks, &asset_refs);
            let key = check_song_core(&mut c, core);
            check_lyrics(&mut c, content, key);
        }
        Body::Slides { content, .. } => check_lyrics(&mut c, content, SongKey::Missing),
        Body::Style { content, .. } => check_marks(&mut c, "/content/marks", &content.marks.marks),
        Body::Theme { content, .. } => {
            crate::theme::validate::check_theme(&mut c, content, &asset_refs);
        }
        Body::Service { core, content } => check_service(&mut c, core, content),
        Body::Countdown { content, .. } => check_countdown(&mut c, content),
        Body::Media { content, .. } => check_media(&mut c, content, &asset_refs),
        Body::Camera { content, .. } => check_camera(&mut c, content),
        Body::Presentation { content, .. } => check_presentation(&mut c, content, &asset_refs),
        Body::Web { content, .. } => check_web(&mut c, content),
        Body::Loop { content, .. } => check_loop(&mut c, "/content", content),
        Body::Opaque { kind, .. } => {
            if !kind.is_known() {
                c.push(
                    "/kind",
                    Problem::UnknownKind {
                        kind: kind.to_string(),
                    },
                );
            }
        }
    }
    c.issues
}

pub use crate::theme::validate::validate_theme_use;

fn check_countdown(c: &mut Checker, content: &crate::countdown::CountdownContent) {
    if content.until.is_some() && content.seconds.is_some() {
        c.push("/content", Problem::CountdownBoth {});
        return;
    }
    if let Some(until) = &content.until
        && crate::countdown::parse_time_of_day(until).is_none()
    {
        c.push(
            "/content/until",
            Problem::InvalidCountdownTime {
                value: until.clone(),
            },
        );
    }
    if content
        .seconds
        .is_some_and(|s| !(s.is_finite() && s > 0.0 && s <= crate::countdown::MAX_SECONDS))
    {
        c.push("/content/seconds", Problem::InvalidCountdownLength {});
    }
}

/// Checks an item's `assets`: each a hash, once, at a path inside the
/// library (or none yet).
fn check_assets(c: &mut Checker, entries: &[crate::asset::AssetEntry]) {
    let mut assets = BTreeSet::new();
    for (index, entry) in entries.iter().enumerate() {
        let path = format!("/assets/{index}");
        if !entry.has_valid_hash() {
            c.push(
                format!("{path}/blake3"),
                Problem::InvalidAssetHash {
                    value: entry.blake3.clone(),
                },
            );
        } else if !assets.insert(entry.blake3.as_str()) {
            c.push(
                path.clone(),
                Problem::DuplicateAsset {
                    value: entry.asset().to_string(),
                },
            );
        }
        // An empty path is a file the library has not placed yet.
        if !entry.path.is_empty() && !crate::asset::is_library_path(&entry.path) {
            c.push(
                format!("{path}/path"),
                Problem::InvalidAssetPath {
                    value: entry.path.clone(),
                },
            );
        }
    }
}

fn check_tracks(c: &mut Checker, tracks: &[crate::song::Track], assets: &[AssetRef]) {
    for (index, track) in tracks.iter().enumerate() {
        if !assets.contains(&track.asset) {
            c.push(
                format!("/core/tracks/{index}/asset"),
                Problem::AssetNotListed {
                    value: track.asset.to_string(),
                },
            );
        }
        if track
            .volume
            .is_some_and(|v| !(v.is_finite() && (0.0..=1.0).contains(&v)))
        {
            c.push(
                format!("/core/tracks/{index}/volume"),
                Problem::InvalidVolume {},
            );
        }
    }
}

fn check_media(c: &mut Checker, content: &crate::media::MediaContent, assets: &[AssetRef]) {
    if !content.media_type.is_known() {
        c.push(
            "/content/type",
            Problem::UnknownMediaType {
                value: content.media_type.to_string(),
            },
        );
    }
    if !assets.contains(&content.asset) {
        c.push(
            "/content/asset",
            Problem::AssetNotListed {
                value: content.asset.to_string(),
            },
        );
    }
    let time_ok = |t: Option<f64>| t.is_none_or(|t| t.is_finite() && t >= 0.0);
    let ordered = match (content.start, content.end) {
        (Some(start), Some(end)) => end > start,
        _ => true,
    };
    if !time_ok(content.start) || !time_ok(content.end) || !ordered {
        c.push("/content", Problem::InvalidMediaTimes {});
    }
    if content
        .volume
        .is_some_and(|v| !(v.is_finite() && (0.0..=1.0).contains(&v)))
    {
        c.push("/content/volume", Problem::InvalidVolume {});
    }
    if let Some(colour) = &content.background
        && !crate::text::is_colour(colour)
    {
        c.push(
            "/content/background",
            Problem::InvalidColour {
                value: colour.clone(),
            },
        );
    }
}

fn check_web(c: &mut Checker, content: &crate::presentation::WebContent) {
    if !crate::presentation::is_web_url(&content.url) {
        c.push(
            "/content/url",
            Problem::InvalidWebUrl {
                value: content.url.clone(),
            },
        );
    }
}

fn check_presentation(
    c: &mut Checker,
    content: &crate::presentation::PresentationContent,
    assets: &[AssetRef],
) {
    if !content.presentation_type.is_known() {
        c.push(
            "/content/type",
            Problem::UnknownPresentationType {
                value: content.presentation_type.to_string(),
            },
        );
    }
    let files = std::iter::once(("/content/asset".to_owned(), &content.asset)).chain(
        content
            .images
            .iter()
            .enumerate()
            .map(|(index, image)| (format!("/content/images/{index}"), image)),
    );
    for (path, asset) in files {
        if !assets.contains(asset) {
            c.push(
                path,
                Problem::AssetNotListed {
                    value: asset.to_string(),
                },
            );
        }
    }
}

fn check_camera(c: &mut Checker, content: &crate::media::CameraContent) {
    let given = |text: &Option<String>| text.as_deref().is_some_and(|t| !t.trim().is_empty());
    let sources = [
        given(&content.device),
        content.url.is_some(),
        given(&content.ndi),
    ];
    if sources.iter().filter(|given| **given).count() != 1 {
        c.push("/content", Problem::LiveFeedSource {});
        return;
    }
    match &content.url {
        Some(url) if !crate::media::is_stream_url(url) => c.push(
            "/content/url",
            Problem::InvalidStreamUrl { value: url.clone() },
        ),
        _ => {}
    }
}

/// A loop's item ids and times.
fn check_loop(c: &mut Checker, path: &str, content: &crate::loops::LoopContent) {
    let positive = |value: f64| value.is_finite() && value > 0.0;
    if let Some(seconds) = content.defaults.seconds.filter(|s| !positive(*s)) {
        c.push(
            format!("{path}/defaults/seconds"),
            Problem::InvalidSeconds {
                value: seconds.to_string(),
            },
        );
    }
    let mut seen = BTreeSet::new();
    for (index, item) in content.items.iter().enumerate() {
        let at = format!("{path}/items/{index}");
        if !crate::ids::is_simple_id(&item.id) {
            c.push(
                format!("{at}/id"),
                Problem::InvalidLoopItemId {
                    id: item.id.clone(),
                },
            );
        } else if !seen.insert(item.id.as_str()) {
            c.push(
                format!("{at}/id"),
                Problem::DuplicateLoopItemId {
                    id: item.id.clone(),
                },
            );
        }
        if let Some(seconds) = item.seconds.filter(|s| !positive(*s)) {
            c.push(
                format!("{at}/seconds"),
                Problem::InvalidSeconds {
                    value: seconds.to_string(),
                },
            );
        }
    }
}

/// An entry names an item (or carries a copy), a passage, or is a heading.
fn check_entry_names_something(c: &mut Checker, path: &str, entry: &crate::service::ServiceEntry) {
    let id = entry.id.clone();
    if entry.is_passage() {
        let named = entry
            .passage
            .as_ref()
            .is_some_and(|p| !p.bible.trim().is_empty() && !p.reference.trim().is_empty());
        if !named {
            c.push(path.to_owned(), Problem::PassageWithoutReference { id });
        }
    } else if entry.is_loop() {
        if entry.loop_content().is_none() {
            c.push(path.to_owned(), Problem::EntryWithoutItem { id });
        }
    } else if !entry.is_heading() && entry.item.is_none() && entry.snapshot.is_none() {
        c.push(path.to_owned(), Problem::EntryWithoutItem { id });
    }
}

fn check_service(
    c: &mut Checker,
    core: &crate::service::ServiceCore,
    content: &crate::service::ServiceContent,
) {
    let date = |t: &str| {
        let b = t.as_bytes();
        b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && t.chars()
                .enumerate()
                .all(|(i, ch)| i == 4 || i == 7 || ch.is_ascii_digit())
    };
    let time = |t: &str| {
        let b = t.as_bytes();
        b.len() == 5
            && b[2] == b':'
            && t.chars()
                .enumerate()
                .all(|(i, ch)| i == 2 || ch.is_ascii_digit())
    };
    if let Some(value) = &core.date
        && !date(value)
    {
        c.push(
            "/core/date",
            Problem::InvalidServiceWhen {
                value: value.clone(),
            },
        );
    }
    if let Some(value) = &core.time
        && !time(value)
    {
        c.push(
            "/core/time",
            Problem::InvalidServiceWhen {
                value: value.clone(),
            },
        );
    }
    let mut seen = BTreeSet::new();
    for (index, entry) in content.entries.iter().enumerate() {
        let path = format!("/content/entries/{index}");
        if !crate::ids::is_simple_id(&entry.id) {
            c.push(
                format!("{path}/id"),
                Problem::InvalidEntryId {
                    id: entry.id.clone(),
                },
            );
        } else if !seen.insert(entry.id.as_str()) {
            c.push(
                format!("{path}/id"),
                Problem::DuplicateEntryId {
                    id: entry.id.clone(),
                },
            );
        }
        check_entry_names_something(c, &path, entry);
        if let Some(looped) = entry.loop_content() {
            check_loop(c, &format!("{path}/loop"), looped);
        }
        let seconds = [
            ("length", entry.length),
            ("start", entry.start),
            ("end", entry.end),
            ("advance/seconds", entry.advance.as_ref().map(|a| a.seconds)),
        ];
        for (name, value) in seconds {
            if let Some(value) = value
                && !(value.is_finite() && value >= 0.0)
            {
                c.push(
                    format!("{path}/{name}"),
                    Problem::InvalidSeconds {
                        value: value.to_string(),
                    },
                );
            }
        }
        if let (Some(start), Some(end)) = (entry.start, entry.end)
            && end <= start
        {
            c.push(
                format!("{path}/end"),
                Problem::EndBeforeStart {
                    id: entry.id.clone(),
                },
            );
        }
    }
}

/// Checks an item, and its metadata against the library's fields.
#[must_use]
pub fn validate_item_in(item: &Item, manifest: &LibraryManifest) -> Vec<Issue> {
    let mut issues = validate_item(item);
    let kind = item.kind();
    for (key, value) in &item.metadata {
        let Some(field) = manifest.field(key) else {
            continue;
        };
        let path = format!("/metadata/{}", escape_pointer(key.as_str()));
        if !field.applies_to(&kind) {
            issues.push(Issue {
                path: path.clone(),
                problem: Problem::MetadataNotForKind {
                    key: key.to_string(),
                    kind: kind.to_string(),
                },
            });
        }
        if !field.accepts(value) {
            issues.push(Issue {
                path,
                problem: Problem::MetadataTypeMismatch {
                    key: key.to_string(),
                    expected: field.field_type.to_string(),
                },
            });
        }
    }
    issues
}

/// Checks a library manifest.
#[must_use]
pub fn validate_manifest(manifest: &LibraryManifest) -> Vec<Issue> {
    let mut c = Checker { issues: Vec::new() };
    let mut keys = BTreeSet::new();
    for (index, field) in manifest.fields.iter().enumerate() {
        let path = format!("/fields/{index}");
        let key = field.key.to_string();
        if !field.key.is_valid() {
            c.push(
                format!("{path}/key"),
                Problem::InvalidMetadataKey { key: key.clone() },
            );
        }
        if !keys.insert(&field.key) {
            c.push(
                format!("{path}/key"),
                Problem::DuplicateFieldKey { key: key.clone() },
            );
        }
        if field.label.trim().is_empty() {
            c.push(
                format!("{path}/label"),
                Problem::EmptyFieldLabel { key: key.clone() },
            );
        }
        match &field.field_type {
            FieldType::Choice if field.choices.is_empty() => {
                c.push(
                    format!("{path}/choices"),
                    Problem::ChoiceWithoutChoices { key },
                );
            }
            FieldType::Unknown(other) => c.push(
                format!("{path}/type"),
                Problem::UnknownFieldType {
                    key,
                    field_type: other.clone(),
                },
            ),
            _ => {}
        }
    }
    c.issues
}

/// The key a variation's key is transposed from.
#[derive(Clone, Copy)]
enum SongKey {
    /// No key (or not a song).
    Missing,
    /// A key that does not parse; already reported.
    Invalid,
    /// A key.
    Key(Key),
}

/// Checks a song's core and returns its key.
fn check_song_core(c: &mut Checker, core: &SongCore) -> SongKey {
    for (index, author) in core.authors.iter().enumerate() {
        if author.name.trim().is_empty() {
            c.push(
                format!("/core/authors/{index}/name"),
                Problem::EmptyAuthorName {},
            );
        }
    }
    if let Some(ccli) = &core.ccli
        && (ccli.is_empty() || !ccli.bytes().all(|b| b.is_ascii_digit()))
    {
        c.push(
            "/core/ccli",
            Problem::InvalidCcli {
                value: ccli.clone(),
            },
        );
    }
    if let Some(tempo) = core.tempo
        && !(tempo > 0.0 && tempo.is_finite())
    {
        c.push(
            "/core/tempo",
            Problem::InvalidTempo {
                value: tempo.to_string(),
            },
        );
    }
    for (index, other) in core.other_keys.iter().enumerate() {
        if let Some(tempo) = other.tempo
            && !(tempo > 0.0 && tempo.is_finite())
        {
            c.push(
                format!("/core/otherKeys/{index}/tempo"),
                Problem::InvalidTempo {
                    value: tempo.to_string(),
                },
            );
        }
        if let Some(key) = other.key.as_deref()
            && Key::parse(key).is_err()
        {
            c.push(
                format!("/core/otherKeys/{index}/key"),
                Problem::InvalidKey {
                    value: key.to_owned(),
                },
            );
        }
    }
    let Some(key) = core.key.as_deref() else {
        return SongKey::Missing;
    };
    if let Ok(key) = Key::parse(key) {
        SongKey::Key(key)
    } else {
        c.push(
            "/core/key",
            Problem::InvalidKey {
                value: key.to_owned(),
            },
        );
        SongKey::Invalid
    }
}

fn check_lyrics(c: &mut Checker, content: &LyricContent, song_key: SongKey) {
    if let Some(language) = &content.language {
        check_language(c, "/content/language", language);
    }
    let mut ids: BTreeSet<&SectionId> = BTreeSet::new();
    for (index, section) in content.sections.iter().enumerate() {
        let path = format!("/content/sections/{index}");
        if !section.id.is_valid() {
            c.push(
                format!("{path}/id"),
                Problem::InvalidSectionId {
                    id: section.id.to_string(),
                },
            );
        }
        if !ids.insert(&section.id) {
            c.push(
                format!("{path}/id"),
                Problem::DuplicateSectionId {
                    id: section.id.to_string(),
                },
            );
        }
        if !section.section_type.is_known() {
            c.push(
                format!("{path}/type"),
                Problem::UnknownSectionType {
                    section_type: section.section_type.to_string(),
                },
            );
        }
        if section.slides.is_empty() {
            c.push(
                format!("{path}/slides"),
                Problem::EmptySection {
                    id: section.id.to_string(),
                },
            );
        }
        check_slides(c, &format!("{path}/slides"), &section.slides);
    }

    let mut variation_ids = BTreeSet::new();
    for (index, variation) in content.variations.iter().enumerate() {
        let path = format!("/content/variations/{index}");
        if !variation_ids.insert(&variation.id) {
            c.push(
                format!("{path}/id"),
                Problem::DuplicateVariationId {
                    id: variation.id.to_string(),
                },
            );
        }
        check_variation(c, &path, variation, &ids, song_key);
    }

    let mut languages: Vec<&LanguageTag> = Vec::new();
    for (language, sections) in &content.translations {
        let path = format!(
            "/content/translations/{}",
            escape_pointer(language.as_str())
        );
        check_language(c, &path, language);
        if languages.iter().any(|l| l.matches(language)) {
            c.push(
                path.clone(),
                Problem::DuplicateTranslation {
                    language: language.to_string(),
                },
            );
        }
        languages.push(language);
        for (section, text) in sections {
            let section_path = format!("{path}/{}", escape_pointer(section.as_str()));
            if !ids.contains(section) {
                c.push(
                    section_path.clone(),
                    Problem::UnknownSectionInTranslation {
                        language: language.to_string(),
                        section: section.to_string(),
                    },
                );
            }
            check_slides(c, &format!("{section_path}/slides"), &text.slides);
        }
    }
}

fn check_variation(
    c: &mut Checker,
    path: &str,
    variation: &Variation,
    ids: &BTreeSet<&SectionId>,
    song_key: SongKey,
) {
    let name = variation.id.to_string();
    if !variation.id.is_valid() {
        c.push(
            format!("{path}/id"),
            Problem::InvalidVariationId { id: name.clone() },
        );
    }
    if variation.name.trim().is_empty() {
        c.push(
            format!("{path}/name"),
            Problem::EmptyVariationName { id: name.clone() },
        );
    }
    if let Some(order) = &variation.order {
        if order.is_empty() {
            c.push(
                format!("{path}/order"),
                Problem::EmptyOrder {
                    variation: name.clone(),
                },
            );
        }
        for (position, section) in order.iter().enumerate() {
            if !ids.contains(section) {
                c.push(
                    format!("{path}/order/{position}"),
                    Problem::UnknownSectionInOrder {
                        variation: name.clone(),
                        section: section.to_string(),
                    },
                );
            }
        }
    }
    for (section, text) in &variation.overrides {
        let override_path = format!("{path}/overrides/{}", escape_pointer(section.as_str()));
        if !ids.contains(section) {
            c.push(
                override_path.clone(),
                Problem::UnknownSectionInOverride {
                    variation: name.clone(),
                    section: section.to_string(),
                },
            );
        }
        check_slides(c, &format!("{override_path}/slides"), &text.slides);
    }
    if let Some(key) = &variation.key {
        match (Key::parse(key), song_key) {
            (Err(_), _) => c.push(
                format!("{path}/key"),
                Problem::InvalidKey { value: key.clone() },
            ),
            (Ok(_), SongKey::Missing) => c.push(
                format!("{path}/key"),
                Problem::VariationKeyWithoutSongKey {
                    variation: name.clone(),
                },
            ),
            (Ok(key), SongKey::Key(song)) if key.minor != song.minor => c.push(
                format!("{path}/key"),
                Problem::KeyModeMismatch {
                    variation: name.clone(),
                    key: key.to_string(),
                    song_key: song.to_string(),
                },
            ),
            _ => {}
        }
    }
    if variation.languages.len() > 2 {
        c.push(
            format!("{path}/languages"),
            Problem::TooManyLanguages {
                variation: name.clone(),
                count: variation.languages.len(),
            },
        );
    }
    let mut seen: Vec<&LanguageTag> = Vec::new();
    for (position, language) in variation.languages.iter().enumerate() {
        let language_path = format!("{path}/languages/{position}");
        check_language(c, &language_path, language);
        if seen.iter().any(|l| l.matches(language)) {
            c.push(
                language_path,
                Problem::DuplicateLanguage {
                    variation: name.clone(),
                    language: language.to_string(),
                },
            );
        }
        seen.push(language);
    }
}

fn check_language(c: &mut Checker, path: &str, language: &LanguageTag) {
    if !language.is_valid() {
        c.push(
            path,
            Problem::InvalidLanguage {
                value: language.to_string(),
            },
        );
    }
}

fn check_slides(c: &mut Checker, path: &str, slides: &[Slide]) {
    for (slide_index, slide) in slides.iter().enumerate() {
        for (line_index, line) in slide.iter().enumerate() {
            let line_path = format!("{path}/{slide_index}/{line_index}");
            check_line(c, &line_path, line);
            let at_edge = line_index == 0 || line_index + 1 == slide.len();
            let after_break = line_index > 0 && slide[line_index - 1].is_break();
            if line.is_break() && (at_edge || after_break) {
                c.push(line_path, Problem::PointlessBreak {});
            }
        }
    }
}

fn check_line(c: &mut Checker, path: &str, line: &Line) {
    match line {
        Line::Break(slide_break) => {
            if !slide_break.kind.is_known() {
                c.push(
                    path,
                    Problem::UnknownBreakKind {
                        kind: slide_break.kind.to_string(),
                    },
                );
            }
        }
        Line::Text(_) => {
            for chord in line.chords() {
                if Chord::parse(chord).is_err() {
                    c.push(
                        path,
                        Problem::UnrecognisedChord {
                            chord: chord.to_owned(),
                        },
                    );
                }
            }
        }
        Line::Runs(runs) => {
            if runs.is_empty() {
                c.push(path, Problem::EmptyRuns {});
            }
            for (index, run) in runs.iter().enumerate() {
                let run_path = format!("{path}/{index}");
                if run.extra.contains_key("text") || run.extra.contains_key("chord") {
                    c.push(run_path.clone(), Problem::RunTextAndChord {});
                }
                if let RunBody::Chord(chord) = &run.body {
                    if chord.is_empty() {
                        c.push(run_path.clone(), Problem::EmptyChord {});
                    } else if Chord::parse(chord).is_err() {
                        c.push(
                            run_path.clone(),
                            Problem::UnrecognisedChord {
                                chord: chord.clone(),
                            },
                        );
                    }
                }
                check_marks(c, &run_path, &run.marks);
            }
        }
    }
}

pub(crate) fn check_marks(c: &mut Checker, path: &str, marks: &Marks) {
    if let Some(caps) = &marks.caps
        && !caps.is_known()
    {
        c.push(
            format!("{path}/caps"),
            Problem::UnknownMarkValue {
                mark: "caps".into(),
                value: caps.to_string(),
            },
        );
    }
    for (name, colour) in [("color", &marks.color), ("highlight", &marks.highlight)] {
        if let Some(colour) = colour
            && !crate::theme::is_theme_colour(colour)
        {
            c.push(
                format!("{path}/{name}"),
                Problem::InvalidColour {
                    value: colour.clone(),
                },
            );
        }
    }
    let numbers = [
        (
            "weight",
            marks
                .weight
                .filter(|w| !(w.is_finite() && (1.0..=1000.0).contains(w))),
        ),
        (
            "letterSpacing",
            marks.letter_spacing.filter(|v| !v.is_finite()),
        ),
        (
            "lineHeight",
            marks.line_height.filter(|v| !(v.is_finite() && *v > 0.0)),
        ),
    ];
    for (mark, value) in numbers {
        if let Some(value) = value {
            c.push(
                format!("{path}/{mark}"),
                Problem::MarkOutOfRange {
                    mark: mark.into(),
                    value: value.to_string(),
                },
            );
        }
    }
    if let Some(size) = marks.size
        && !(size > 0.0 && size.is_finite())
    {
        c.push(
            format!("{path}/size"),
            Problem::InvalidSize {
                value: size.to_string(),
            },
        );
    }
}
