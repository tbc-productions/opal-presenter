//! Values passed to and returned from the library's commands and queries.
//!
//! Items travel as JSON in Opal's file format (`opal-item`, version 1; the
//! schema is `schemas/opal-item.v1.schema.json`), so assistants and the
//! interface see exactly what is saved.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A problem described for people: a Fluent message with its variables,
/// and the same in English for logs and assistants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Problem {
    /// The Fluent message, such as `library-load-not-json`.
    pub fluent_id: String,
    /// The message's variables.
    pub args: BTreeMap<String, String>,
    /// The problem in English.
    pub message: String,
}

/// Something an import could not import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ImportSkip {
    /// Where it was: a file, or a record in a database
    /// (`songs.sqlite#12`).
    pub source: String,
    /// Its title or name, when it got far enough to have one.
    pub item: Option<String>,
    /// Why it was left out.
    pub reason: Problem,
}

/// A file in the library that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileIssue {
    /// The file, relative to the library folder, with `/` between parts.
    pub path: String,
    /// Why it cannot be read.
    pub problem: Problem,
}

/// The open library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryInfo {
    /// The library's id, from its manifest.
    pub id: String,
    /// The library's name.
    pub name: String,
    /// The library folder.
    pub root: String,
    /// How many items it has.
    pub items: usize,
    /// How many items have more than one file (`library.list_conflicts`).
    pub conflicts: usize,
    /// Files that cannot be read.
    pub unreadable: Vec<FileIssue>,
    /// Files a sync client has not downloaded to this computer yet.
    pub placeholders: usize,
    /// The custom metadata fields the manifest declares, as written there.
    pub fields: Vec<serde_json::Value>,
    /// The id of the library's default theme, or null for Opal's built-in
    /// theme.
    pub default_theme: Option<String>,
    /// The id of the library's theme for Bible passages, or null when they
    /// use the default.
    pub bible_theme: Option<String>,
    /// Searches saved under a name for the Media and Presentations tabs
    /// (`library.save_filter`), in the order they were saved.
    #[serde(default)]
    pub saved_filters: Vec<SavedFilterInfo>,
    /// Languages of the library's own (`library.add_language`), in the
    /// order they were added.
    #[serde(default)]
    pub languages: Vec<LanguageInfo>,
    /// Whether several people use it from a shared folder.
    #[serde(default)]
    pub shared: bool,
    /// How many earlier versions of each item it keeps, 0 to 50.
    #[serde(default = "default_versions_to_keep")]
    pub versions_to_keep: u32,
    /// Whether changing it needs the person's name.
    #[serde(default)]
    pub require_contributor_name: bool,
}

/// A language of the library's own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LanguageInfo {
    /// Its tag, such as `en-x-kriol`.
    pub tag: String,
    /// Its name, such as "Kriol".
    pub name: String,
}

/// A tab whose items can be put in folders: Media (pictures, videos,
/// sounds and live feeds, in the library's `media/` folder) or
/// Presentations (custom slides, countdowns, web pages and presentation
/// files, in `presentations/`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FolderTab {
    /// The Media tab.
    #[default]
    Media,
    /// The Presentations tab.
    Presentations,
}

impl FolderTab {
    /// Its name, as in saved filters.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Media => "media",
            Self::Presentations => "presentations",
        }
    }

    /// The tab of this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "media" => Some(Self::Media),
            "presentations" => Some(Self::Presentations),
            _ => None,
        }
    }

    /// The library tab it is.
    #[must_use]
    pub const fn tab(self) -> crate::LibraryTab {
        match self {
            Self::Media => crate::LibraryTab::Media,
            Self::Presentations => crate::LibraryTab::Presentations,
        }
    }
}

/// A search saved under a name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SavedFilterInfo {
    /// Its name.
    pub name: String,
    /// The tab it belongs to.
    pub tab: FolderTab,
    /// The words searched for.
    #[serde(default)]
    pub query: String,
    /// Only items in this folder of the tab and the folders in it, such as
    /// `Backgrounds/Christmas`; null for every folder.
    #[serde(default)]
    pub folder: Option<String>,
    /// Only items with all of these tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Only these types (the hits' `type`, such as `video`); every type
    /// when empty.
    #[serde(default)]
    pub types: Vec<String>,
    /// Only favourites.
    #[serde(default)]
    pub favourites: bool,
}

/// One folder of a tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FolderInfo {
    /// Its path within the tab, with `/` between folders, such as
    /// `Backgrounds/Christmas`.
    pub path: String,
    /// Its own name, the last part of the path.
    pub name: String,
    /// How many of the tab's items are in it, counting the folders in it.
    pub items: usize,
}

/// The answer to `library.folders`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FolderList {
    /// The state revision of the last library change.
    pub revision: u64,
    /// Every folder, each before the folders in it, in alphabetical order.
    pub folders: Vec<FolderInfo>,
}

/// A tag and how many items have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TagCount {
    /// The tag, as most items write it.
    pub tag: String,
    /// How many items have it.
    pub items: usize,
}

/// The answer to `library.tags`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TagList {
    /// The state revision of the last library change.
    pub revision: u64,
    /// The tags, in alphabetical order.
    pub tags: Vec<TagCount>,
}

/// The library's Bibles (`bible.list`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BibleList {
    /// Each Bible, by name.
    pub bibles: Vec<BibleSummary>,
}

/// Freely licensed Bibles that can be downloaded (`bible.catalogue`), from
/// fetch.bible.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BibleCatalogue {
    /// Each translation: English first, then by language and name.
    pub translations: Vec<CatalogueBible>,
}

/// A translation that can be downloaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CatalogueBible {
    /// Its id, for `bible.download`, such as `eng_bsb`.
    pub id: String,
    /// Its name in English.
    pub name: String,
    /// Its name in its own language, when that differs.
    #[serde(default)]
    pub local_name: Option<String>,
    /// Its short name, such as "BSB".
    pub abbreviation: String,
    /// Its language: two letters where there is a code, otherwise three.
    pub language: String,
    /// The language's name in English.
    pub language_name: String,
    /// The year it was published.
    #[serde(default)]
    pub year: Option<u32>,
    /// Its licence by name, such as "Public domain" or "CC BY-NC-ND".
    pub licence: String,
    /// Where the licence is written out.
    #[serde(default)]
    pub licence_url: Option<String>,
    /// Who to credit.
    pub attribution: String,
    /// It has all 66 books (otherwise some, such as the New Testament).
    pub whole: bool,
    /// How many books it has.
    pub books: u32,
    /// fetch.bible recommends it.
    pub recommended: bool,
}

/// One Bible in the library.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each says whether its books have one kind of mark"
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BibleSummary {
    /// Its id, for `bible.passage` and `live.show_passage`.
    pub id: String,
    /// Its name, such as "World English Bible".
    pub name: String,
    /// Its abbreviation, such as "WEB".
    pub abbreviation: String,
    /// Its language, or null.
    pub language: Option<String>,
    /// The words slides show with its passages (the footer's
    /// `{attribution}`), or null.
    #[serde(default)]
    pub attribution: Option<String>,
    /// Its copyright and the terms it may be used under, for the church's
    /// records (never shown on slides), or null.
    #[serde(default)]
    pub copyright: Option<String>,
    /// Whether it marks where paragraphs and lines of poetry start, so
    /// passages from it keep them on slides.
    #[serde(default)]
    pub paragraphs: bool,
    /// Whether it marks the words of Jesus.
    #[serde(default)]
    pub words_of_jesus: bool,
    /// Whether it has section headings.
    #[serde(default)]
    pub headings: bool,
    /// Whether it has footnotes.
    #[serde(default)]
    pub notes: bool,
    /// How many books it has.
    #[serde(default)]
    pub books: u32,
}

/// What Bible files hold (`bible.inspect`), before they are imported.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each says whether its books have one kind of mark"
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BibleFileInfo {
    /// The translation's name as the files give it, or empty. When they
    /// give only a code naming a well-known translation, such as
    /// "ENGLISHNLT", that translation's name ("New Living Translation").
    pub name: String,
    /// Its abbreviation, worked out the same way ("NLT"), or empty.
    pub abbreviation: String,
    /// Its language, or null.
    pub language: Option<String>,
    /// The words slides show with its passages, as the files give them, or
    /// null.
    pub attribution: Option<String>,
    /// How many books it has.
    pub books: u32,
    /// The names of books the files have that Opal could not place among
    /// the 66 (such as books of the deuterocanon); they are kept under
    /// these names. Empty when every book was placed.
    #[serde(default)]
    pub unrecognised_books: Vec<String>,
    /// Whether it marks where paragraphs and lines of poetry start.
    #[serde(default)]
    pub paragraphs: bool,
    /// Whether it marks the words of Jesus.
    #[serde(default)]
    pub words_of_jesus: bool,
    /// Whether it has section headings.
    #[serde(default)]
    pub headings: bool,
    /// Whether it has footnotes.
    #[serde(default)]
    pub notes: bool,
}

/// Verses found by their words (`bible.search`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BibleSearchResults {
    /// The verses found, in the Bible's order, up to the limit.
    pub verses: Vec<FoundVerseText>,
    /// How many verses have the words, including those past the limit.
    pub total: u32,
}

/// A verse found by its words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FoundVerseText {
    /// Its reference in this Bible's book names, such as `John 3:16`, for
    /// `bible.passage`.
    pub reference: String,
    /// Its book's OSIS id, such as `John`.
    pub book: String,
    /// Its chapter number.
    pub chapter: u16,
    /// Its verse number.
    pub verse: u16,
    /// Its text.
    pub text: String,
}

/// A Bible's books (`bible.books`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BibleBooks {
    /// Each book, in order.
    pub books: Vec<BibleBook>,
}

/// One book of a Bible.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BibleBook {
    /// Its OSIS id, such as `John`.
    pub id: String,
    /// Its name as this computer shows book names (Settings › Bibles).
    pub name: String,
    /// Every name it can be typed as, for suggesting while a reference is
    /// typed: the Bible's own name for it, then its name in the
    /// interface's language, each once.
    #[serde(default)]
    pub names: Vec<String>,
    /// Its chapters' numbers.
    pub chapters: Vec<u16>,
}

/// A passage's verses (`bible.passage`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PassageText {
    /// The reference as this Bible names its books, such as "John 3:16–18".
    pub reference: String,
    /// The Bible's short name.
    pub abbreviation: String,
    /// The verses, in order.
    pub verses: Vec<PassageVerseText>,
}

/// One verse of a passage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PassageVerseText {
    /// The book's OSIS id, such as `John`.
    pub book: String,
    /// The chapter.
    pub chapter: u16,
    /// The verse number.
    pub verse: u16,
    /// The words.
    pub text: String,
    /// The words of Jesus in them: `[start, end]` in characters, end
    /// exclusive.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wj: Vec<(usize, usize)>,
    /// Section headings before the words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headings: Vec<String>,
    /// Footnotes: where each caller goes (after that many characters) and
    /// the note's words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<(usize, String)>,
}

/// The answer to `library.theme_for`: the theme an item is shown with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ItemTheme {
    /// The theme's id, or null for Opal's built-in theme.
    pub theme: Option<String>,
    /// The theme's title, or null for Opal's built-in theme.
    pub title: Option<String>,
    /// Which rule chose it: `entry`, `item`, `service_bible`, `bible`,
    /// `service`, `default` or `builtin`.
    pub source: String,
    /// The theme level it was chosen at (`settings.set_theme_level`).
    #[serde(default)]
    pub level: crate::ThemeLevel,
    /// The theme item, as in its file, or null for Opal's built-in theme.
    pub item: Option<serde_json::Value>,
    /// Themes the rule named but the library does not have, highest first.
    pub missing: Vec<MissingTheme>,
}

/// The answer to `library.file_details`: what an item's file says about
/// itself. Each is absent when it doesn't apply or couldn't be read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileDetails {
    /// Its size in bytes.
    pub size: Option<u64>,
    /// The name its type goes by, such as `JPEG` or `MP4`. A presentation
    /// or PDF has none: its kind already says.
    pub format: Option<String>,
    /// How a video's pictures are packed, such as `HEVC`.
    pub codec: Option<String>,
    /// How many slides a presentation shows, or pages a PDF has.
    pub slides: Option<u32>,
    /// A presentation's slide width and height, in the file's own units;
    /// only their ratio means anything here.
    pub slide_size: Option<[u32; 2]>,
    /// When a presentation or PDF says it was last changed (RFC 3339).
    pub modified: Option<String>,
}

/// The answer to `library.presentation_fonts`: the fonts a presentation
/// names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PresentationFonts {
    /// Each font, by name.
    pub fonts: Vec<PresentationFont>,
}

/// A font a presentation names, and where it comes from on this
/// computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PresentationFont {
    /// Its family name, as the file has it.
    pub name: String,
    /// How many of the slides shown use it.
    pub slides: usize,
    /// `installed` (this computer or Opal has it), `stand_in` (a font
    /// with the same letter widths, `other`, is used), `in_file` (the
    /// presentation carries it), `added` (the item added its file),
    /// `replaced` (the item uses `other` in its place) or `missing`
    /// (nothing has it, and Opal's own font shows).
    pub source: String,
    /// The font used instead, for `stand_in` and `replaced`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<String>,
}

/// The answer to `library.missing_fonts`: the presentations asked about
/// that Opal draws.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MissingFonts {
    /// Each one, by id, with the fonts it names that nothing here has:
    /// none when it has them all, or while it hasn't been drawn on this
    /// computer.
    pub presentations: BTreeMap<String, Vec<String>>,
}

/// The answer to `library.theme_usage`: where a theme is used.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThemeUsage {
    /// It is the library's default theme (songs, slides and everything
    /// else without its own).
    pub default: bool,
    /// It is the library's theme for Bible passages.
    pub bible: bool,
    /// Items and services that choose it, by title.
    pub users: Vec<ThemeUser>,
}

/// The answer to `bible.usage`: what uses a Bible.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BibleUsage {
    /// It is the Bible chosen first on this computer (the default).
    pub default: bool,
    /// The open and recent services with passages from it.
    pub services: Vec<BibleServiceUse>,
}

/// A service with passages from a Bible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BibleServiceUse {
    /// Its title.
    pub title: String,
    /// Its file, or null for the open service when it has none yet.
    pub path: Option<String>,
}

/// An item or service that uses a theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ThemeUser {
    /// Its id.
    pub id: String,
    /// Its title.
    pub title: String,
    /// Its kind: `song`, `slides`, `service` and so on.
    pub kind: String,
}

/// A theme the theme rule named but the library does not have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MissingTheme {
    /// Which rule named it.
    pub source: String,
    /// Its id.
    pub id: String,
}

/// A library this computer knows (`library.list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KnownLibrary {
    /// Its folder.
    pub path: String,
    /// Its name, or null when its folder can't be read (moved, or on a
    /// disk that isn't connected).
    pub name: Option<String>,
    /// Whether it is the open library.
    pub open: bool,
    /// Whether several people use it from a shared folder
    /// (`library.set_history`).
    #[serde(default)]
    pub shared: bool,
    /// How many earlier versions of each item it keeps, 0 to 50.
    #[serde(default = "default_versions_to_keep")]
    pub versions_to_keep: u32,
    /// Whether changing it needs the person's name.
    #[serde(default)]
    pub require_contributor_name: bool,
}

const fn default_versions_to_keep() -> u32 {
    10
}

/// One kept version of an item, as `item.list_versions` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ItemVersionInfo {
    /// The version's name, for `item.get_version` and the commands that
    /// take a version.
    pub version: String,
    /// When it arrived in this library (UTC, RFC 3339).
    pub arrived: String,
    /// Its version hash: the same content has the same hash in every
    /// library.
    pub hash: String,
    /// Who wrote it, or null when they gave no name.
    pub by: Option<String>,
    /// When they wrote it, or null when not recorded.
    pub at: Option<String>,
    /// The library it was copied from, when it came by Copy to library.
    pub copied_from: Option<String>,
    /// Who copied it, when it was copied.
    pub copied_by: Option<String>,
    /// When it was copied.
    pub copied_at: Option<String>,
    /// Whether it is the item as it is now.
    pub current: bool,
}

/// The answer to `item.list_versions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ItemVersions {
    /// The item's id.
    pub id: String,
    /// The kept versions, newest first.
    pub versions: Vec<ItemVersionInfo>,
    /// How many versions the library keeps of each item.
    pub versions_to_keep: u32,
}

/// A detail that differs between two versions of an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ComparedDetail {
    /// Which detail: `title`, `authors`, `copyright`, `ccli`, `songbooks`
    /// or `order` (an arrangement's order, key or languages).
    pub field: String,
    /// For `order`, the arrangement's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrangement: Option<String>,
    /// The chosen version's value, or null when it hasn't this detail
    /// (for `order`, when it hasn't the arrangement).
    pub version: Option<String>,
    /// The other side's value, likewise.
    pub other: Option<String>,
}

/// A section of two versions, lined up by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ComparedSection {
    /// The section's name, such as "Verse 1".
    pub name: String,
    /// The chosen version's slides (each slide's lines, one string per
    /// slide), or null when it hasn't this section.
    pub version: Option<Vec<String>>,
    /// The other side's slides, likewise.
    pub other: Option<Vec<String>>,
    /// Whether the slides differ: their words, or for custom slides how
    /// they look (`restyled`).
    pub changed: bool,
    /// Custom slides only: whether the section looks different, by the
    /// theme the item chooses or its changes to it, even where its words
    /// are the same.
    #[serde(default)]
    pub restyled: bool,
}

/// The answer to `item.compare_versions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VersionComparison {
    /// The details that differ. Notes don't count.
    pub details: Vec<ComparedDetail>,
    /// Every section of either side, in the chosen version's order and
    /// then the other's.
    pub sections: Vec<ComparedSection>,
    /// Whether nothing differs that the comparison shows.
    pub same: bool,
}

/// An item, or one arrangement of a song, that one library has and the
/// other hasn't.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryDifference {
    /// The item's id.
    pub id: String,
    /// Its title.
    pub title: String,
    /// Its kind, such as `song`.
    pub kind: String,
    /// For an arrangement the other library's song hasn't, its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrangement: Option<String>,
    /// What copying it adds to the other library, in bytes.
    pub size: u64,
    /// Who saved it last, if known.
    pub by: Option<String>,
    /// When it last changed.
    pub changed: Option<String>,
}

/// The answer to `library.compare`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryComparison {
    /// The open library's name.
    pub mine: String,
    /// The other library's name.
    pub theirs: String,
    /// What the other library has that the open one hasn't, by title.
    pub only_theirs: Vec<LibraryDifference>,
    /// What the open library has that the other hasn't, by title.
    pub only_mine: Vec<LibraryDifference>,
}

/// What to do with an arrangement both libraries have that differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArrangementKeep {
    /// Keep the other library's, and add the copied one beside it as
    /// "… (from <library>)".
    Both,
    /// Use the copied one; the other library's stays in History.
    Copied,
    /// Keep the other library's and leave the copied one out.
    Mine,
}

/// The choice for one arrangement that differs (`library.copy_items`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ArrangementChoice {
    /// The song, by id.
    pub item: String,
    /// The arrangement, by id.
    pub arrangement: String,
    /// What to do with it.
    pub keep: ArrangementKeep,
}

/// One side of an arrangement that differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ArrangementOutline {
    /// Its name.
    pub name: String,
    /// Its key, if it sets one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Its sections in order, by label, such as `V1`.
    pub order: Vec<String>,
}

/// A song's arrangement both libraries have that differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ArrangementDifference {
    /// The song's id.
    pub item: String,
    /// Its title.
    pub title: String,
    /// The arrangement's id.
    pub arrangement: String,
    /// The arrangement in the library copied to.
    pub mine: ArrangementOutline,
    /// The arrangement being copied.
    pub copied: ArrangementOutline,
}

/// The answer to `library.differing_arrangements`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ArrangementDifferences {
    /// The name of the library copied to.
    pub to: String,
    /// The name of the library copied from.
    pub from: String,
    /// The arrangements that differ.
    pub arrangements: Vec<ArrangementDifference>,
}

/// The answer to `library.item_preview`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ItemPreview {
    /// The item's title.
    pub title: String,
    /// Its kind, such as `song`.
    pub kind: String,
    /// Its slides' words, one string a slide; empty for media and
    /// presentations.
    pub slides: Vec<String>,
    /// A picture's or video's file on this computer, when it is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Whether the file is a video.
    #[serde(default)]
    pub video: bool,
    /// How many pictures `library.thumbnail` draws for it: a presentation's
    /// slides, or 1 for a picture or video; 0 when it shows words.
    #[serde(default)]
    pub pictures: u32,
    /// A video's length, in seconds, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

/// One row of What's new (`library.list_changes`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SharedChange {
    /// The item's id.
    pub id: String,
    /// Its title.
    pub title: String,
    /// Its kind, such as `song`.
    pub kind: String,
    /// `new`, `updated`, or `arrangement` for a song's new arrangement.
    pub change: String,
    /// For an arrangement, its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrangement: Option<String>,
    /// Who saved it, if they gave a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// When it was saved (RFC 3339).
    pub when: String,
    /// The item file's size, in bytes.
    pub size: u64,
}

/// What changed in one shared library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SharedLibraryChanges {
    /// Its folder.
    pub path: String,
    /// Its name.
    pub name: String,
    /// The changes, by title.
    pub changes: Vec<SharedChange>,
}

/// The answer to `library.list_changes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SharedChanges {
    /// Each shared library that isn't open, in the list's order.
    pub libraries: Vec<SharedLibraryChanges>,
}

/// How many changes a shared library has (`SharedChangesCounted`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SharedCount {
    /// Its folder.
    pub path: String,
    /// Its name.
    pub name: String,
    /// How many rows What's new lists for it.
    pub count: u32,
}

/// The answer to `item.get_version`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ItemVersion {
    /// The version as `item.list_versions` lists it.
    pub info: ItemVersionInfo,
    /// The whole item as it was, in Opal's file format.
    pub item: serde_json::Value,
}

/// The answer to `library.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryList {
    /// The libraries, in the order they were first opened here.
    pub libraries: Vec<KnownLibrary>,
}

/// The answer to `library.stats`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryStats {
    /// Its item files: every `*.opal` file outside hidden folders, as the
    /// library finds them when it opens. Kept versions, the trash and
    /// Bibles aren't items.
    pub items: u32,
    /// The bytes in every file in its folder, including the items' files,
    /// kept versions, the trash and Bibles.
    pub bytes: u64,
}

/// The answer to `library.state`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryState {
    /// The state revision of the last library change. Library events with
    /// a higher revision came after this snapshot.
    pub revision: u64,
    /// The open library, or null when none is open.
    pub library: Option<LibraryInfo>,
}

/// An item in a list: enough to show it and to fetch it with
/// `library.get_item`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ItemInfo {
    /// The item's id (a UUID).
    pub id: String,
    /// Its kind, such as `song`.
    pub kind: String,
    /// Its title.
    pub title: String,
    /// Its file, relative to the library folder.
    pub path: String,
    /// Whether it was made by a newer version of Opal and cannot be
    /// changed.
    pub read_only: bool,
    /// How many errors validation found.
    pub errors: u32,
    /// How many warnings validation found.
    pub warnings: u32,
    /// When it was created (RFC 3339), if known.
    pub created: Option<String>,
    /// When it was last changed (RFC 3339), if known.
    pub modified: Option<String>,
    /// Why its file cannot be read now, if it cannot. The rest is from the
    /// last time it could be.
    pub problem: Option<Problem>,
    /// Whether more than one file has this item's id
    /// (`library.list_conflicts`).
    pub conflict: bool,
    /// Marked as a favourite.
    #[serde(default)]
    pub favourite: bool,
    /// Its folder in the Media or Presentations tab, such as
    /// `Backgrounds/Christmas`; empty at the top of the tab, and for items
    /// of other tabs.
    #[serde(default)]
    pub folder: String,
    /// A theme's use: which items may choose it (`all`, `bible`,
    /// `countdown`, `songs`, `songsAndPresentations` or `presentations`).
    /// Absent for other items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme_for: Option<String>,
}

/// How serious a validation issue is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum IssueSeverity {
    /// Worth knowing; the item is valid.
    Warning,
    /// The item breaks a rule of the format and cannot be saved until it
    /// is fixed.
    Error,
}

/// Something validation found in an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ItemIssue {
    /// Where, as a JSON Pointer such as `/content/sections/1/id`.
    pub path: String,
    /// How serious it is.
    pub severity: IssueSeverity,
    /// What is wrong.
    pub problem: Problem,
}

/// The answer to `library.get_item`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ItemDetails {
    /// The state revision of the last library change.
    pub revision: u64,
    /// The item in a list.
    pub info: ItemInfo,
    /// The whole item, in Opal's file format (`opal-item` version 1).
    /// Change it and pass it to `library.save_item`.
    pub item: serde_json::Value,
    /// What validation found.
    pub issues: Vec<ItemIssue>,
}

/// The answer to `library.read_item_file`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ItemFromFile {
    /// The item, in Opal's file format, with a new id.
    pub item: serde_json::Value,
}

/// How the files in a conflict came to share an id, judging by their names
/// and contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    /// A sync client (Dropbox, `OneDrive`, iCloud, Syncthing, Nextcloud) kept
    /// both sides of a conflict.
    SyncConflict,
    /// Someone copied the file, probably to make a new item from it.
    Copy,
    /// Two files with one id and nothing else to go on.
    DuplicateId,
}

/// A way to resolve a conflict.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConflictAction {
    /// Keep `file`; move the others to the trash.
    #[default]
    Keep,
    /// Make `file` a separate item with a new id.
    KeepSeparate,
    /// Add the song or slides in `file` to the one in `into` as a new
    /// variation, then move `file` to the trash.
    AddAsVariation,
}

/// What Opal suggests doing about a conflict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConflictSuggestion {
    /// What to do.
    pub action: ConflictAction,
    /// The file it applies to.
    pub file: String,
    /// For `add_as_variation`, the file that gains the variation.
    pub into: Option<String>,
}

/// One of the files in a conflict, with everything needed to show it
/// beside the others.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent facts about a file"
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConflictFileInfo {
    /// The file, relative to the library folder.
    pub path: String,
    /// Whether Opal shows this file for the item until the conflict is
    /// resolved.
    pub primary: bool,
    /// The sync client whose conflicted-copy name the file has
    /// (`dropbox`, `one_drive`, `i_cloud`, `syncthing`, `nextcloud`), if any.
    pub sync_client: Option<String>,
    /// Whether the name is a file manager's copy name (`name copy.opal`,
    /// `name - Copy.opal`).
    pub copy_name: bool,
    /// The file's size in bytes.
    pub size: u64,
    /// When the file was last written (RFC 3339, UTC).
    pub file_modified: Option<String>,
    /// Whether its bytes are the same as the primary file's.
    pub identical: bool,
    /// Whether it was made by a newer version of Opal.
    pub read_only: bool,
    /// Why it cannot be read, if it cannot.
    pub problem: Option<Problem>,
    /// The whole item in it, in Opal's file format, if it can be read.
    pub item: Option<serde_json::Value>,
}

/// Several files with one item id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConflictInfo {
    /// The id the files share.
    pub id: String,
    /// How they probably came about.
    pub kind: ConflictKind,
    /// What Opal suggests.
    pub suggested: ConflictSuggestion,
    /// The files, the primary first.
    pub files: Vec<ConflictFileInfo>,
}

/// The answer to `library.list_restricted_fonts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RestrictedFonts {
    /// The fonts' names, in order, each once.
    pub fonts: Vec<String>,
}

/// The answer to `library.list_conflicts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConflictList {
    /// The state revision of the last library change.
    pub revision: u64,
    /// Every conflict.
    pub conflicts: Vec<ConflictInfo>,
}

/// How to order search results.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchSort {
    /// Best match first; by title when there is no query.
    #[default]
    Relevance,
    /// By title.
    Title,
    /// Most recently changed first.
    Modified,
    /// Most recently created first.
    Created,
    /// By the custom metadata field named in `sort_field`.
    Field,
    /// By the column named in `sort_field`: `type`, one of the song
    /// columns (`authors`, `ccli`, `key`, `tempo` and so on), or a custom
    /// metadata key.
    Column,
}

/// Keeps only items whose custom metadata field has a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldFilter {
    /// The metadata key, such as `org.mychurch:campus`.
    pub key: String,
    /// The value to match, ignoring case. A `tags` field matches when any of
    /// its tags is this value.
    pub value: String,
}

/// One search result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SearchHit {
    /// The item.
    #[serde(flatten)]
    pub item: ItemInfo,
    /// Where the query matched, with the matching words in `[` `]`, if
    /// not in the title.
    pub snippet: Option<String>,
    /// What sort of item it is (the `type` column): `song`, `slides`,
    /// `countdown`, `web`, `presentation`, `media`, `live_feed`, `theme`,
    /// `style` or `service`.
    #[serde(rename = "type", default)]
    pub item_type: String,
    /// Its other column values as text, by column: the song columns
    /// (`authors`, `ccli`, `key`, `tempo`, `copyright`, `topics`,
    /// `songbooks`, `alternate_titles`), the media columns (`duration`,
    /// `size`, `file_name`), a loop's `items` (how many), `folder` and
    /// `tags`, and custom metadata by key. Columns with no value are left
    /// out.
    #[serde(default)]
    pub columns: BTreeMap<String, String>,
}

/// The answer to `library.search`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SearchResults {
    /// The state revision of the last library change.
    pub revision: u64,
    /// How many items match in all (`hits` holds at most `limit`).
    pub total: usize,
    /// The matching items, in order.
    pub hits: Vec<SearchHit>,
}

/// What a song match agreed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MatchedOn {
    /// The CCLI number is the same.
    Ccli,
    /// The title, or one of the song's alternate titles, is the same or
    /// nearly.
    Title,
    /// Most of the words are in the song, in the same order.
    Words,
}

/// A variation of a song or slides item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VariationSummary {
    /// Its id, for `service.add`.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// A song that may be the one asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SongMatch {
    /// The song.
    #[serde(flatten)]
    pub item: ItemInfo,
    /// How sure, from 0 to 1: 1 is certain (or the same CCLI number), and
    /// under 0.5 is a guess to check.
    pub score: f64,
    /// What agreed, strongest first.
    pub matched: Vec<MatchedOn>,
    /// Its variations, the default first. Empty when it has none (every
    /// section shows once).
    pub variations: Vec<VariationSummary>,
}

/// The answer to `library.match_songs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SongMatches {
    /// The state revision of the last library change.
    pub revision: u64,
    /// The songs, best first. Empty when nothing is alike.
    pub matches: Vec<SongMatch>,
}

/// A field of songs that names things shared between songs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SharedField {
    /// Authors, by name.
    #[default]
    Authors,
    /// Topics.
    Topics,
    /// Songbooks, by name (each song keeps its own number in the book).
    Songbooks,
}

/// A value of a shared field and how many songs use it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SharedValue {
    /// The value as written, such as an author's name.
    pub value: String,
    /// How many songs use it.
    pub songs: usize,
    /// Their titles, in alphabetical order.
    #[serde(default)]
    pub song_titles: Vec<String>,
}

/// The values of a shared field (`library.list_shared_values`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SharedValues {
    /// The state revision of the last library change.
    pub revision: u64,
    /// The values, in alphabetical order (ignoring case and accents), so
    /// spellings of the same name sit together.
    pub values: Vec<SharedValue>,
}

/// Songs that are probably the same song.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DuplicateSongs {
    /// The songs, by title.
    pub songs: Vec<ItemInfo>,
    /// Whether they all have the same CCLI number.
    pub same_ccli: bool,
    /// Whether they all have the same title (ignoring case, accents and
    /// punctuation).
    pub same_title: bool,
    /// How alike their words are, from 0 to 1, where 1 means one song's
    /// words are all in the other.
    pub words: f64,
}

/// Songs that are probably duplicates (`library.find_duplicates`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Duplicates {
    /// The state revision of the last library change.
    pub revision: u64,
    /// Groups of songs that are probably the same song, largest first.
    pub groups: Vec<DuplicateSongs>,
}

/// What to do with a pack's item whose id the library already has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PackItemChoice {
    /// Replace the library's item with the pack's.
    Update,
    /// Import it as a separate item with a new id.
    Copy,
    /// Keep the library's item and leave this one out.
    Skip,
}

/// What to do with a pack's style whose name the library already uses for
/// a different style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PackStyleChoice {
    /// Change the library's style to look like the pack's; imported items
    /// use the library's style.
    UseTheirs,
    /// Import the pack's style as a separate style with the same name;
    /// imported items keep their own look.
    KeepBoth,
    /// Imported items use the library's style; the pack's is left out.
    MapToMine,
}

/// How a pack's item meets the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PackClash {
    /// The library has nothing like it.
    None,
    /// The library has an item with the same id (`items` choices).
    SameId,
    /// The library has a different style with the same name (`styles`
    /// choices).
    StyleName,
}

/// One item in a pack, and how importing would treat it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PackItemInfo {
    /// The item's id in the pack.
    pub id: String,
    /// Its kind.
    pub kind: String,
    /// Its title.
    pub title: String,
    /// How it meets the library.
    pub clash: PackClash,
    /// For `same_id`: the library's title for that item. For
    /// `style_name`: the library's style's id.
    pub library_item: Option<String>,
    /// Whether the library's item or style is the same as the pack's.
    pub identical: bool,
    /// For `same_id`, what importing does unless told otherwise.
    pub default_item: Option<PackItemChoice>,
    /// For `style_name`, what importing does unless told otherwise.
    pub default_style: Option<PackStyleChoice>,
}

/// The answer to `library.inspect_pack`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PackContents {
    /// Every item, those asked for when the pack was made first.
    pub items: Vec<PackItemInfo>,
    /// How many assets the pack has.
    pub assets: usize,
    /// How many of them the library does not have yet.
    pub new_assets: usize,
}
