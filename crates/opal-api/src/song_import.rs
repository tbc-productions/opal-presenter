//! Songs read from copied text or a document (`library.prepare_song`), to
//! be checked by a person before they are added (`library.add_song`), and
//! the optional language model that can tidy them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A song read from copied text or a document, not yet in the library.
///
/// Its words keep a record of every change made to the text as it was
/// pasted (a comma added, a spelling changed, a section label guessed), so
/// each can be shown and undone before the song is added.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SongDraft {
    /// The title. Its segments show a correction, such as a character the
    /// copy lost.
    pub title: DraftLine,
    /// The authors, each a person's name.
    pub authors: Vec<String>,
    /// The CCLI song number, digits only.
    pub ccli: Option<String>,
    /// The key, such as `G` or `Bbm`.
    pub key: Option<String>,
    /// The copyright line, as written in the source.
    pub copyright: Option<String>,
    /// The publisher or administrator.
    pub publisher: Option<String>,
    /// Subjects, such as `Praise`.
    pub topics: Vec<String>,
    /// The verse order as the song editor's tags (`V1 C1 V2 C1`), when
    /// the source sings its sections in an order it shows.
    pub verse_order: Option<String>,
    /// The words, section by section.
    pub sections: Vec<DraftSection>,
    /// Every change from the source, by id; segments and labels name them.
    pub changes: Vec<DraftChange>,
    /// The source's lines, each marked with whether it was used.
    pub source: Vec<SourceLine>,
    /// The language model that tidied the words, by name; null when none
    /// did.
    pub model: Option<String>,
    /// Why the language model's changes were not used, when it was asked
    /// and they weren't.
    pub model_problem: Option<String>,
}

/// A section of a [`SongDraft`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DraftSection {
    /// The section's label, such as `Verse 1` or `Chorus`.
    pub label: String,
    /// The change that made the label (one Opal guessed), if it isn't the
    /// source's own.
    pub label_change: Option<u32>,
    /// The slides, each a list of lines.
    pub slides: Vec<Vec<DraftLine>>,
}

/// A line of text in pieces, so changes from the source can be shown.
/// Its text is its segments' text, leaving out removed ones.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DraftLine {
    /// The pieces, in order.
    pub segments: Vec<DraftSegment>,
}

impl DraftLine {
    /// A line with no changes.
    #[must_use]
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            segments: vec![DraftSegment {
                text: text.into(),
                change: None,
                removed: false,
            }],
        }
    }

    /// The line's text: its segments' text, leaving out removed ones.
    #[must_use]
    pub fn text(&self) -> String {
        self.segments
            .iter()
            .filter(|segment| !segment.removed)
            .map(|segment| segment.text.as_str())
            .collect()
    }

    /// Undoes or redoes a change: every segment of `change` swaps between
    /// shown and removed.
    pub fn toggle(&mut self, change: u32) {
        for segment in &mut self.segments {
            if segment.change == Some(change) {
                segment.removed = !segment.removed;
            }
        }
    }
}

/// A piece of a [`DraftLine`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DraftSegment {
    /// The text.
    pub text: String,
    /// The change this piece belongs to; null for the source's own text.
    pub change: Option<u32>,
    /// The piece is not in the line: text the change took out, or text it
    /// added that has been undone.
    pub removed: bool,
}

/// A change from the source, made by Opal's rules or the language model.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DraftChange {
    /// The change's id, unique in the draft.
    pub id: u32,
    /// What changed.
    pub kind: DraftChangeKind,
    /// Whether the language model made it, rather than Opal's rules.
    pub model: bool,
}

/// What a [`DraftChange`] changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DraftChangeKind {
    /// A comma, full stop or other mark added or removed.
    #[default]
    Punctuation,
    /// Capital letters changed.
    Capitals,
    /// A word's spelling changed to the language's.
    Spelling,
    /// A section label Opal guessed.
    Label,
    /// The title corrected from elsewhere in the source.
    Title,
}

/// A line of the source, as pasted or read from the document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SourceLine {
    /// The line's text.
    pub text: String,
    /// Whether the song uses it.
    pub used: bool,
}

/// What goes between copyright holders in a song read from copied text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CopyrightSeparator {
    /// As the source writes it.
    #[default]
    AsWritten,
    /// A vertical bar: `Atlas Mountain Songs | sixsteps Music`.
    Bar,
}

/// The optional language model that tidies songs read from copied text
/// (`settings.set_language_model`). It runs on this computer, and only
/// when turned on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct LanguageModelSettings {
    /// Whether to use the language model. Off unless turned on.
    pub on: bool,
    /// A model file of the user's own (GGUF) to use instead of the built-in
    /// model, as a path on this computer; null for the built-in one.
    pub custom_file: Option<String>,
    /// The instructions it is given, with `{language}` where the language
    /// goes; null for Opal's own.
    pub instructions: Option<String>,
    /// What goes between copyright holders.
    pub copyright_separator: CopyrightSeparator,
}

impl LanguageModelSettings {
    /// Whether these are the defaults.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// The language model's state on this computer (`language_model.status`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct LanguageModelStatus {
    /// The model in use, by name: the built-in model's, or the custom
    /// file's.
    pub name: String,
    /// The model's file, when it is on this computer.
    pub file: Option<String>,
    /// The model file's size in bytes, when it is on this computer.
    pub bytes: Option<u64>,
    /// Whether everything needed to run the model is on this computer.
    pub ready: bool,
    /// Bytes `language_model.download` would fetch: the engine that runs
    /// models, and the built-in model, whichever are missing.
    pub download_bytes: u64,
    /// A download under way: bytes so far, of how many.
    pub downloading: Option<(u64, u64)>,
    /// The built-in model a custom file is a copy of, by name.
    pub same_as: Option<String>,
    /// What is wrong with a custom file, said for a person.
    pub problem: Option<String>,
}
