//! Services (`kind: service`): the running order for one gathering.
//!
//! A service is an ordered list of entries. An entry names a library item by
//! id, with the variation and languages to show, the operator's notes and a
//! planned length, and optional changes for this service only (a theme,
//! a transition, advancing by itself, where media starts and ends). An entry
//! may also carry a snapshot of its item, so the service still opens on a
//! computer without that library, and a heading entry divides the order
//! ("Sermon", "Communion"). A loop is one entry: a library loop, or one
//! that belongs to this service only (`"type": "loop"`, see
//! [`crate::loops`]).
//!
//! The format is specified in `docs/format/library-item.md` (Services).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Extra;
use crate::ids::{ItemId, LanguageTag, VariationId};
use crate::item::{Item, ThemeRef};
use crate::names::named_enum;
use crate::theme::{LibraryThemes, Transition};

/// A service's `core`: when it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ServiceCore {
    /// The date, `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    /// The starting time, `HH:MM` (24-hour).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// The title is still made from the computer's service name pattern,
    /// so it follows the date and time.
    #[serde(
        rename = "titleAuto",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub title_auto: bool,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A service's `content`: its themes and its entries in order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ServiceContent {
    /// The themes for this service: used for items that do not choose their
    /// own, ahead of the library's (the theme rule).
    #[serde(default, skip_serializing_if = "LibraryThemes::is_empty")]
    pub themes: LibraryThemes,
    /// The entries, in running order.
    #[serde(default)]
    pub entries: Vec<ServiceEntry>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

named_enum! {
    /// What an entry is.
    pub enum EntryType {
        /// A library item (the default).
        Item = "item",
        /// A heading that divides the order; it shows nothing.
        Heading = "heading",
        /// A Bible passage (`passage`), read from the library's Bible when
        /// it is shown.
        Passage = "passage",
        /// A loop that belongs to this service only (`loop`).
        Loop = "loop",
    }
}

/// One entry in a service.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ServiceEntry {
    /// The entry's id, unique within the service: letters, digits, `-` and
    /// `_`. The same item may appear twice, so entries have their own ids.
    pub id: String,
    /// What it is; `item` when absent.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub entry_type: Option<EntryType>,
    /// The library item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemId>,
    /// A Bible passage's Bible and reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passage: Option<PassageRef>,
    /// A loop only in this service: the loop itself. (Earlier development
    /// builds wrote a loop name here; such a value is kept as written.)
    #[serde(rename = "loop", default, skip_serializing_if = "Option::is_none")]
    pub looped: Option<EntryLoop>,
    /// The title to show: the item's title when it was added, or a
    /// heading's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// A title for this service only, shown instead of `title` (not for
    /// headings, whose `title` is their words).
    #[serde(rename = "ownTitle", default, skip_serializing_if = "Option::is_none")]
    pub own_title: Option<String>,
    /// The variation to show; the item's default when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variation: Option<VariationId>,
    /// One language, or two shown together; the variation's when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<LanguageTag>,
    /// The operator's notes (shown in the service panel and on stage).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// The planned length, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    /// A theme for this entry only, with its changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeRef>,
    /// The transition into this entry's slides, for this service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// The transition into this entry when it replaces the item before it
    /// live; absent for the computer's default.
    #[serde(
        rename = "itemTransition",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub item_transition: Option<Transition>,
    /// Moving to the next slide by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advance: Option<Advance>,
    /// Media: where to start, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    /// Media: where to stop, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    /// A copy of the item as it was when the service was last saved, so the
    /// service opens without the library. Kept exactly as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Value>,
    /// The entry shows its `snapshot` rather than the library's item: the
    /// service kept its own copy when the item was changed (a song saved
    /// while "update the service" was off), or the words were changed for
    /// this service only.
    #[serde(
        rename = "useSnapshot",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub use_snapshot: bool,
    /// The `snapshot` was changed for this service only, so saving the
    /// library's item leaves it as it is (Own words for songs and custom
    /// slides, Own changes for loops).
    #[serde(
        rename = "ownCopy",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub own_copy: bool,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A Bible passage in a service.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PassageRef {
    /// The library's Bible, by id (its file's name in `bibles/`).
    pub bible: String,
    /// The reference, as typed: `John 3:16-18`.
    pub reference: String,
    /// How the verses go on the slides: `verse_per_slide`,
    /// `verse_per_line`, `continuous` or `continuous_whole_verses`; Opal's
    /// default when absent or not one of these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verse_layout: Option<String>,
    /// Another Bible, by id, whose words for the same verses go under the
    /// first's on each slide.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_bible: Option<String>,
    /// The words of the verses the passage shows, from each of its Bibles,
    /// carried with a service sent as a pack so it shows on a computer
    /// without those Bibles. Empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub carried: Vec<CarriedBible>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl PassageRef {
    /// The carried words from the Bible `id`, if the passage has them.
    #[must_use]
    pub fn carried(&self, id: &str) -> Option<&CarriedBible> {
        self.carried.iter().find(|carried| carried.bible == id)
    }
}

/// The verses a passage shows from one Bible, with what its slides need
/// to say about the Bible (its name, short name, copyright and licence).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CarriedBible {
    /// The Bible's id in the library the words came from (a passage's
    /// `bible` or `secondBible`).
    pub bible: String,
    /// The Bible's details, as its file gives them: `name`,
    /// `abbreviation`, `language`, `copyright`, `licence` and any others.
    pub info: serde_json::Map<String, Value>,
    /// Only the books, chapters and verses the passage shows.
    pub books: Vec<CarriedBook>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A book of a [`CarriedBible`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CarriedBook {
    /// Its OSIS id, such as `John`.
    pub id: String,
    /// Its name in that Bible.
    pub name: String,
    /// The chapters, in order.
    pub chapters: Vec<CarriedChapter>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A chapter of a [`CarriedBook`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CarriedChapter {
    /// Its number, from 1.
    pub number: u16,
    /// The verses shown, in order.
    pub verses: Vec<CarriedVerse>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// One verse of a [`CarriedChapter`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CarriedVerse {
    /// Its number, from 1.
    pub number: u16,
    /// Its words, as plain text.
    pub text: String,
    /// Where paragraphs and lines of poetry start in it, as its Bible's
    /// file writes them: `[at, kind]`, `at` counted in characters from the
    /// start of the text, `kind` `p` or `q1` to `q3`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub breaks: Vec<(usize, String)>,
    /// The words of Jesus in it: `[start, end]` in characters, end
    /// exclusive.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wj: Vec<(usize, usize)>,
    /// Section headings before its words: `[kind, text]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headings: Vec<(String, String)>,
    /// Its footnotes: `[at, text]`, the caller after character `at`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<(usize, String)>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A service entry's `loop`: the loop's content, or a value from an
/// earlier development build (a loop's name), kept as written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EntryLoop {
    /// The loop.
    Content(Box<crate::loops::LoopContent>),
    /// Anything else, kept as written and otherwise ignored.
    Kept(Value),
}

/// Moving on by itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Advance {
    /// Seconds on each slide.
    pub seconds: f64,
    /// After the last slide, start again from the first.
    #[serde(rename = "loop", default, skip_serializing_if = "Option::is_none")]
    pub looped: Option<bool>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl ServiceEntry {
    /// An entry for `item`, with its title.
    #[must_use]
    pub fn of_item(id: impl Into<String>, item: &Item) -> Self {
        Self {
            id: id.into(),
            item: Some(item.id),
            title: Some(item.title.clone()),
            ..Self::default()
        }
    }

    /// A heading entry.
    #[must_use]
    pub fn heading(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            entry_type: Some(EntryType::Heading),
            title: Some(title.into()),
            ..Self::default()
        }
    }

    /// An entry for a Bible passage, with `title` (the reference as the
    /// Bible names its books).
    #[must_use]
    pub fn of_passage(
        id: impl Into<String>,
        passage: PassageRef,
        title: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            entry_type: Some(EntryType::Passage),
            passage: Some(passage),
            title: Some(title.into()),
            ..Self::default()
        }
    }

    /// Whether it is a Bible passage.
    #[must_use]
    pub fn is_passage(&self) -> bool {
        self.entry_type == Some(EntryType::Passage)
    }

    /// A loop only in this service, with its title.
    #[must_use]
    pub fn of_loop(
        id: impl Into<String>,
        title: impl Into<String>,
        content: crate::loops::LoopContent,
    ) -> Self {
        Self {
            id: id.into(),
            entry_type: Some(EntryType::Loop),
            looped: Some(EntryLoop::Content(Box::new(content))),
            title: Some(title.into()),
            ..Self::default()
        }
    }

    /// Whether it is a loop only in this service.
    #[must_use]
    pub fn is_loop(&self) -> bool {
        self.entry_type == Some(EntryType::Loop)
    }

    /// The loop of a loop only in this service.
    #[must_use]
    pub fn loop_content(&self) -> Option<&crate::loops::LoopContent> {
        match &self.looped {
            Some(EntryLoop::Content(content)) if self.is_loop() => Some(content),
            _ => None,
        }
    }

    /// The same, to change.
    pub fn loop_content_mut(&mut self) -> Option<&mut crate::loops::LoopContent> {
        let is_loop = self.is_loop();
        match &mut self.looped {
            Some(EntryLoop::Content(content)) if is_loop => Some(content),
            _ => None,
        }
    }

    /// Whether it is a heading.
    #[must_use]
    pub fn is_heading(&self) -> bool {
        self.entry_type == Some(EntryType::Heading)
    }

    /// The title to show: its own for this service, else `title`.
    #[must_use]
    pub fn shown_title(&self) -> &str {
        self.own_title
            .as_deref()
            .filter(|_| !(self.is_heading() || self.is_loop()))
            .or(self.title.as_deref())
            .unwrap_or_default()
    }

    /// The snapshot as an item, if it has a readable one.
    #[must_use]
    pub fn snapshot_item(&self) -> Option<Item> {
        let bytes = serde_json::to_vec(self.snapshot.as_ref()?).ok()?;
        Item::from_slice(&bytes).ok().map(|loaded| loaded.item)
    }
}

impl ServiceContent {
    /// The entry with `id`.
    #[must_use]
    pub fn entry(&self, id: &str) -> Option<&ServiceEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// The entry's place in the order.
    #[must_use]
    pub fn position(&self, id: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.id == id)
    }

    /// An entry id not yet used: `e1`, `e2`…
    #[must_use]
    pub fn new_entry_id(&self) -> String {
        // One more than there are entries is always enough to find a gap.
        (1..=self.entries.len() + 1)
            .map(|n| format!("e{n}"))
            .find(|id| self.entry(id).is_none())
            .unwrap_or_default()
    }

    /// The planned length of every entry that has one, in seconds.
    #[must_use]
    pub fn planned_length(&self) -> f64 {
        self.entries.iter().filter_map(|e| e.length).sum()
    }

    /// The planned time from the start of the service to the start of each
    /// entry, in seconds.
    #[must_use]
    pub fn planned_starts(&self) -> Vec<f64> {
        let mut at = 0.0;
        self.entries
            .iter()
            .map(|entry| {
                let start = at;
                at += entry.length.unwrap_or(0.0);
                start
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_ids_and_timing() {
        let mut content = ServiceContent::default();
        assert_eq!(content.new_entry_id(), "e1");
        content.entries.push(ServiceEntry {
            id: "e1".into(),
            length: Some(240.0),
            ..ServiceEntry::default()
        });
        content.entries.push(ServiceEntry::heading("e2", "Sermon"));
        content.entries.push(ServiceEntry {
            id: "e3".into(),
            length: Some(1500.0),
            ..ServiceEntry::default()
        });
        assert_eq!(content.new_entry_id(), "e4");
        assert!((content.planned_length() - 1740.0).abs() < 1e-9);
        assert_eq!(content.planned_starts(), [0.0, 240.0, 240.0]);
        assert_eq!(content.position("e3"), Some(2));
        assert!(content.entry("e2").unwrap().is_heading());
    }

    #[test]
    fn an_old_loop_name_is_kept_and_ignored() {
        let entry: ServiceEntry =
            serde_json::from_value(serde_json::json!({"id": "e1", "loop": "loop1"})).unwrap();
        assert!(!entry.is_loop());
        assert_eq!(entry.loop_content(), None);
        assert_eq!(
            serde_json::to_value(&entry).unwrap(),
            serde_json::json!({"id": "e1", "loop": "loop1"})
        );
        let entry = ServiceEntry::of_loop("e2", "Notices", crate::loops::LoopContent::default());
        assert!(entry.is_loop() && entry.loop_content().is_some());
    }
}
