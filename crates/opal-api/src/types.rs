//! Values passed to and returned from commands and queries.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Event, Kind, Scope};

/// What the live output shows instead of the slide while blanked.
///
/// Stage displays keep showing the live slide whatever the mode, so the
/// people on stage can carry on. More modes may follow; MCP clients must
/// not assume this
/// list is complete.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlankMode {
    /// A black screen.
    #[default]
    Black,
    /// The theme's background, without any text.
    Background,
    /// The church logo set with `settings.set_logo`, or Opal's own when
    /// no logo is set.
    Logo,
    /// The computer's own desktop: the audience outputs step aside, so
    /// whatever else is on that screen shows (a video call, a browser).
    Desktop,
}

impl BlankMode {
    /// Every blank mode.
    pub const ALL: [Self; 4] = [Self::Black, Self::Background, Self::Logo, Self::Desktop];

    /// The Fluent message naming this mode in menus.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::Black => "blank-mode-black",
            Self::Background => "blank-mode-background",
            Self::Logo => "blank-mode-logo",
            Self::Desktop => "blank-mode-desktop",
        }
    }
}

/// Names an output (an audience screen, the stage display, an NDI stream).
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct OutputId(pub String);

impl OutputId {
    /// The main audience output's id.
    pub const MAIN: &'static str = "main";

    /// Makes an output id.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The main audience output.
    #[must_use]
    pub fn main() -> Self {
        Self::new(Self::MAIN)
    }
}

impl fmt::Display for OutputId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What every successful command returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Receipt {
    /// The state revision after the command. Revisions go up by one for each
    /// command that changed something, and every event carries the revision
    /// it produced.
    pub revision: u64,
    /// What changed, in order. Empty if the command changed nothing, such as
    /// moving forward on the last slide.
    #[schemars(schema_with = "receipt_events_schema")]
    pub events: Vec<Event>,
}

/// The schema of [`Receipt::events`], kept short: every command's result
/// schema includes it, and the full event union would repeat dozens of
/// event types (and every error they can carry) once per command. The full
/// union is the `event` schema of the registry's schema document, and the
/// `/events` stream sends the same events.
fn receipt_events_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
    schemars::json_schema!({
        "type": "array",
        "items": {
            "type": "object",
            "description": "One change. `type` names it; the other fields depend on the type, and match the same event on the `/events` stream.",
            "required": ["type"],
            "properties": {
                "type": {
                    "type": "string",
                    "description": "The event's name, such as `slides_replaced` or `live_slide_changed`."
                }
            },
            "additionalProperties": true
        }
    })
}

impl Receipt {
    /// Whether the command changed anything.
    #[must_use]
    pub fn changed(&self) -> bool {
        !self.events.is_empty()
    }
}

/// The state of the live output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LiveState {
    /// The state revision this snapshot was taken at.
    pub revision: u64,
    /// The text of each loaded slide.
    pub slides: Vec<String>,
    /// For each slide, where its text is raised or lowered (superscript or
    /// subscript, such as verse numbers and footnote letters): each part's
    /// first character and the one after its last. Empty when no slide has
    /// any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raised: Vec<Vec<[usize; 2]>>,
    /// Each slide's speaker notes (a presentation's, as its author wrote
    /// them), as plain text with a line for each paragraph, a bulleted or
    /// numbered one after its bullet or number: one for each
    /// slide, empty for a slide without. Empty when no slide has any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Where each slide's notes are bold, italic, underlined or struck
    /// through: one list for each slide, as `notes` has. Empty when no
    /// slide's notes have any formatting.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes_marks: Vec<Vec<TextMark>>,
    /// The zero-based index of the live slide, or null when no slides are
    /// loaded.
    pub index: Option<usize>,
    /// How many clicks of the live slide's builds have played, when it is
    /// a presentation's slide with animations: `live.next_slide` plays the
    /// next before it moves on. 0 for a slide as it comes up.
    #[serde(default, skip_serializing_if = "crate::event::is_zero")]
    pub build: usize,
    /// How many clicks the live slide's builds take in all; 0 for a slide
    /// with none.
    #[serde(default, skip_serializing_if = "crate::event::is_zero")]
    pub builds: usize,
    /// How the output is blanked, or null when the slide is showing.
    pub blank: Option<BlankMode>,
    /// The item the slides came from (`live.load_item`), or null for text
    /// slides.
    pub item: Option<LiveItem>,
    /// Moving on by itself (`live.set_advance`), or null when the operator
    /// moves between slides.
    #[serde(default)]
    pub advance: Option<AutoAdvance>,
    /// For a presentation Opal draws whose file times its slides: how
    /// many seconds each slide stays before it moves on by itself, null
    /// for a slide that waits. Empty when no slide is timed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timings: Vec<Option<f64>>,
    /// Whether those timings run: the presentation's own choice, else
    /// the computer's setting, else what `live.set_timings` last said for what is live.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timings_on: bool,
    /// Whether speaker notes show beside the slides in the interface: as
    /// `live.show_notes` last said for what is live, else the
    /// presentation's own choice, else the computer's setting.
    #[serde(default)]
    pub notes_on: bool,
    /// How many seconds are left before the live slide moves on by its
    /// timing, as this snapshot was taken; null when it won't (it waits,
    /// its timings are off, it has clicks left to play, it is the last
    /// slide or the output is blanked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing_left: Option<f64>,
    /// The alert shown over the slide on audience outputs
    /// (`live.show_alert`), or null.
    #[serde(default)]
    pub alert: Option<String>,
    /// How the alert showing looks and moves, or null when none is.
    #[serde(default)]
    pub alert_shown: Option<crate::ShownAlert>,
    /// Alerts waiting to show when this one hides, in order.
    #[serde(default)]
    pub alerts_waiting: Vec<String>,
    /// Whether the live video or sound is paused.
    #[serde(default)]
    pub media_paused: bool,
    /// The live song's track playing (its place in the item's `tracks`),
    /// or null.
    #[serde(default)]
    pub track: Option<usize>,
    /// How far the live video, sound or track has got, or null when none
    /// plays (or this copy of Opal can't play them).
    #[serde(default)]
    pub media: Option<MediaProgress>,
    /// Where the live loop is (`live.control_loop`), or null when no loop
    /// is live.
    #[serde(default)]
    pub looping: Option<LoopStatus>,
}

/// What is in Preview: an item waiting to go live, and the slide it will
/// start at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PreviewState {
    /// The state revision this snapshot was taken at.
    pub revision: u64,
    /// The text of each slide.
    pub slides: Vec<String>,
    /// For each slide, where its text is raised or lowered (superscript or
    /// subscript, such as verse numbers and footnote letters): each part's
    /// first character and the one after its last. Empty when no slide has
    /// any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raised: Vec<Vec<[usize; 2]>>,
    /// Each slide's speaker notes (a presentation's, as its author wrote
    /// them), as plain text with a line for each paragraph, a bulleted or
    /// numbered one after its bullet or number: one for each
    /// slide, empty for a slide without. Empty when no slide has any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Where each slide's notes are bold, italic, underlined or struck
    /// through: one list for each slide, as `notes` has. Empty when no
    /// slide's notes have any formatting.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes_marks: Vec<Vec<TextMark>>,
    /// The zero-based index of the chosen slide, or null when Preview is
    /// empty.
    pub index: Option<usize>,
    /// How many clicks of the chosen slide's animations have played
    /// (`preview.next_slide`); 0 before the first.
    #[serde(default)]
    pub build: usize,
    /// How many clicks the chosen slide's animations take in all; 0 for a
    /// slide without any.
    #[serde(default)]
    pub builds: usize,
    /// The item in Preview, or null.
    pub item: Option<LiveItem>,
    /// The service entry it came from (`preview.load_entry`), or null.
    #[serde(default)]
    pub entry: Option<String>,
    /// The id of the library item in Preview, for editing it or adding it
    /// to the service; null for a Bible passage, a loop or an item
    /// only the service has.
    #[serde(default)]
    pub library_item: Option<String>,
    /// How far the video or sound in Preview has got, or null when none
    /// is playing (it stops when it goes live).
    #[serde(default)]
    pub media: Option<MediaProgress>,
    /// For a presentation Opal draws whose file times its slides: how
    /// many seconds each slide stays before it moves on by itself, null
    /// for a slide that waits. Empty when no slide is timed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timings: Vec<Option<f64>>,
    /// Whether those timings run: the presentation's own choice, else
    /// the computer's setting.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timings_on: bool,
    /// Whether speaker notes show beside the slides: as
    /// `preview.show_notes` last said for what is in Preview, else the
    /// presentation's own choice, else the computer's setting.
    #[serde(default)]
    pub notes_on: bool,
    /// Whether Preview is moving through the slides by those timings
    /// (`preview.play_timings`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timings_playing: bool,
    /// While it is, the seconds before Preview's slide moves on, or null
    /// for a slide that waits and for the last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing_left: Option<f64>,
    /// Where the loop in Preview is (`preview.control_loop`), or null when
    /// no loop is in Preview.
    #[serde(default)]
    pub looping: Option<LoopStatus>,
}

/// Where a loop showing in Live or Preview is (`loop_changed`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LoopStatus {
    /// The slide showing, from 0, among the loop's slides.
    pub slide: usize,
    /// The loop's item showing, from 0.
    pub item: usize,
    /// How many of the loop's items show (missing ones are left out).
    pub items: usize,
    /// The round, from 1.
    pub round: u32,
    /// How many rounds it goes, or null for ever.
    pub rounds: Option<u32>,
    /// Seconds the slide has shown.
    pub elapsed: f64,
    /// Seconds before it moves on, or null while that isn't known (a
    /// video whose length isn't known yet).
    pub remaining: Option<f64>,
    /// Seconds left in this round, or null while that isn't known.
    pub round_remaining: Option<f64>,
    /// Whether it is paused.
    pub paused: bool,
    /// Whether it goes round again after its last item (the Repeat toggle,
    /// for this showing only).
    pub repeat: bool,
    /// Whether it has finished: its rounds are done, or it reached its
    /// last item with Repeat off.
    pub finished: bool,
}

/// Moving to the next slide by itself, for announcement loops and the like.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AutoAdvance {
    /// Seconds on each slide.
    pub seconds: f64,
    /// After the last slide, start again from the first. Otherwise it stops
    /// on the last slide.
    pub looped: bool,
}

impl AutoAdvance {
    /// The shortest time on a slide.
    pub const MIN_SECONDS: f64 = 0.5;
    /// The longest time on a slide: an hour.
    pub const MAX_SECONDS: f64 = 3600.0;
}

/// The open service (`service.state`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ServiceState {
    /// The state revision this snapshot was taken at.
    pub revision: u64,
    /// The open service, or null when none is open.
    pub service: Option<ServiceInfo>,
}

/// A service as `service.state` describes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ServiceInfo {
    /// Its id.
    pub id: String,
    /// Its title.
    pub title: String,
    /// Its date, `YYYY-MM-DD`, or null.
    pub date: Option<String>,
    /// Its starting time, `HH:MM`, or null.
    #[serde(default)]
    pub time: Option<String>,
    /// The service's theme for items that do not choose their own, by id,
    /// or null for the library's.
    #[serde(default)]
    pub theme: Option<String>,
    /// The service's theme for Bible passages, by id, or null.
    #[serde(default)]
    pub bible_theme: Option<String>,
    /// Whether it is saved in its file as it is now.
    pub saved: bool,
    /// Its file, as an absolute path, or null before it is first saved.
    #[serde(default)]
    pub file: Option<String>,
    /// The planned length of the whole service, in seconds.
    pub planned_length: f64,
    /// The entries, in running order.
    pub entries: Vec<EntryInfo>,
    /// The entry shown live, or null.
    pub live_entry: Option<String>,
    /// It was recovered after Opal stopped unexpectedly, and has not been
    /// saved since.
    pub recovered: bool,
}

/// An entry of the open service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EntryInfo {
    /// Its id, for `service.*` and `live.go_to_entry`.
    pub id: String,
    /// `item`, `heading`, `passage`, or `loop` for a loop kept in the
    /// service alone (a library loop is an `item`).
    pub kind: String,
    /// The item's kind, such as `song` or `countdown`, when it is in the
    /// library.
    #[serde(default)]
    pub item_kind: Option<String>,
    /// What sort of presentation or media its item is, such as
    /// `powerpoint`, `pdf` or `video`; null for other items.
    #[serde(default)]
    pub item_type: Option<String>,
    /// A passage's Bible and reference, or null.
    #[serde(default)]
    pub passage: Option<EntryPassage>,
    /// The item's id, or null for a heading.
    pub item: Option<String>,
    /// The title shown.
    pub title: String,
    /// The title of its item (or passage) when the entry shows another:
    /// one of its own for this service (`service.set_entry`), or the
    /// item's from before it was renamed in the library. Null otherwise.
    #[serde(default)]
    pub original_title: Option<String>,
    /// Whether the Service panel shows its slides under it
    /// (`service.expand`).
    #[serde(default)]
    pub expanded: bool,
    /// Whether it shows its own copy for this service rather than its
    /// library item (`service.edit_here`, or kept when the song was
    /// changed while the service doesn't follow song edits): Own words for
    /// songs and custom slides, Own changes for loops.
    #[serde(default)]
    pub own_copy: bool,
    /// A loop's items, times and rounds (a loop only in this service, or a
    /// library loop as this service shows it), or null for anything else.
    #[serde(default)]
    pub looping: Option<EntryLoop>,
    /// The variation shown, or null for the item's default.
    pub variation: Option<String>,
    /// The name of the arrangement shown, when it isn't its item's default
    /// (first) one; null otherwise, or while no library is open.
    #[serde(default)]
    pub variation_name: Option<String>,
    /// The operator's notes, or null.
    pub notes: Option<String>,
    /// The planned length in seconds, or null.
    pub length: Option<f64>,
    /// Whether it moves on by itself when shown, or null.
    #[serde(default)]
    pub advance: Option<AutoAdvance>,
    /// When it is planned to start, in seconds from the start of the
    /// service.
    pub planned_start: f64,
    /// The theme chosen for this entry, by id, or null for the usual one.
    #[serde(default)]
    pub theme: Option<String>,
    /// The transition between this entry's slides, or null for its
    /// theme's.
    #[serde(default)]
    pub transition: Option<EntryTransition>,
    /// The transition into this entry when it replaces the item before it
    /// live, or null for the computer's default (Settings › Service).
    #[serde(default)]
    pub item_transition: Option<EntryTransition>,
    /// Whether it is a video or sound, which can start and end part way.
    #[serde(default)]
    pub plays: bool,
    /// Media: where it starts playing, in seconds, or null.
    #[serde(default)]
    pub start: Option<f64>,
    /// Media: where it stops playing, in seconds, or null.
    #[serde(default)]
    pub end: Option<f64>,
    /// What is wrong with it, or null: its item or the item's file is gone
    /// or can't be read, or its Bible or theme isn't in the library.
    /// Nothing is checked while no library is open.
    #[serde(default)]
    pub problem: Option<EntryProblem>,
}

/// Something wrong with a service entry (`EntryInfo.problem`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EntryProblem {
    /// `error` when it can't be shown; `warning` when it shows, but not
    /// as planned (a passage shows the words it keeps, an entry the usual
    /// theme).
    pub severity: crate::IssueSeverity,
    /// What is wrong, and what to do about it.
    pub problem: crate::Problem,
}

/// A loop in the service (`EntryInfo.looping`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EntryLoop {
    /// The loop's Default time for its items, in seconds.
    pub default_seconds: f64,
    /// The loop's Default transition, or null for each slide's own.
    #[serde(default)]
    pub default_transition: Option<EntryTransition>,
    /// How many rounds it goes, or null for ever.
    #[serde(default)]
    pub times: Option<u32>,
    /// What shows after the last round.
    #[serde(default)]
    pub then: LoopEnd,
    /// Its items, in the order they show.
    pub items: Vec<LoopItemInfo>,
}

/// One of a loop's items (`EntryLoop.items`).
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a separate fact about the item, as `service.state` reports it"
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LoopItemInfo {
    /// Its id within the loop, for the `loop.*` commands.
    pub id: String,
    /// The library item's id.
    pub item: String,
    /// The library item's title (as it was added, when it has gone
    /// missing).
    pub title: String,
    /// `slides`, `picture`, `video`, `presentation`, `countdown` or `web`;
    /// null while no library is open, or when the item has gone missing.
    #[serde(default)]
    pub kind: Option<String>,
    /// Its own time, in seconds (for a presentation, each page's), or null
    /// for the loop's Default (a video or countdown: until it ends).
    #[serde(default)]
    pub seconds: Option<f64>,
    /// It shows until it ends: a video or countdown without a time of its
    /// own.
    #[serde(default)]
    pub until_end: bool,
    /// Its own transition, or null for the loop's Default.
    #[serde(default)]
    pub transition: Option<EntryTransition>,
    /// A presentation's pages (`1-3,5`), or null for every page.
    #[serde(default)]
    pub pages: Option<String>,
    /// A video's sound: false when it is off.
    #[serde(default = "sound_on")]
    pub sound: bool,
    /// A countdown that ends the loop when it reaches zero.
    #[serde(default)]
    pub ends_loop: bool,
    /// Custom slides changed for this service only.
    #[serde(default)]
    pub own_copy: bool,
    /// The library item has gone missing: it is skipped when the loop
    /// plays.
    #[serde(default)]
    pub missing: bool,
}

const fn sound_on() -> bool {
    true
}

/// What shows after a loop's last round.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoopEnd {
    /// Stay on the last item.
    #[default]
    Last,
    /// A black screen.
    Black,
    /// The theme's background, with no words.
    Theme,
    /// The next service item.
    Next,
}

impl LoopEnd {
    /// Its name in loop files and commands.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Last => "last",
            Self::Black => "black",
            Self::Theme => "theme",
            Self::Next => "next",
        }
    }

    /// The value named `name`, if it is one.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        [Self::Last, Self::Black, Self::Theme, Self::Next]
            .into_iter()
            .find(|end| end.name() == name)
    }
}

/// What `live.control_loop` and `preview.control_loop` do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoopAction {
    /// Carry on moving through it.
    #[default]
    Play,
    /// Stop moving on, holding the slide showing.
    Pause,
    /// Start again from the first slide and the first round.
    Restart,
    /// Stop the loop: it stays on the slide showing and moves on no more.
    Stop,
    /// Go round again after the last item (`on`), or stop on it, for this
    /// showing only.
    Repeat,
}

/// How long a loop's items show (`loop.set_timing`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoopTime {
    /// The loop's Default (a video or countdown: until it ends).
    Default,
    /// Until it ends: a video or countdown.
    UntilEnd,
    /// This many seconds.
    Seconds(f64),
}

/// A library item to add to a loop (`loop.add_items`), as the core found
/// it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LoopItemChoice {
    /// The library item's id.
    pub item: String,
    /// Its title.
    pub title: String,
    /// `slides`, `picture`, `video`, `presentation`, `countdown` or `web`.
    pub kind: String,
}

/// A transition chosen for a service entry, or the computer's default
/// between items.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EntryTransition {
    /// `cut`, `fade`, `through-black`, `blur-in`, `drop-in`, `fade-and-scale`,
    /// `rise`, `reveal`, `film-dissolve`, `slide`, `wipe`, `cover`, `uncover`, `split`,
    /// `zoom`, `circle`, `diamond`, `box`, `plus`, `clock`, `wedge`, `wheel`,
    /// `blinds`, `checkerboard`, `bars`, `strips`, `comb`, `newsflash`,
    /// `dissolve`, `flash`, `ripple`, `honeycomb`, `glitter`, `shred`,
    /// `window`, `cube`, `flip`, `doors`, `pan`, `ferris-wheel`, `conveyor`,
    /// `gallery` or `fly-through`.
    pub kind: String,
    /// How long it takes, in seconds, or null for the default (half a
    /// second).
    pub seconds: Option<f64>,
    /// The way it goes, for a kind that goes one: `left`, `right`, `up` or
    /// `down`; `in` or `out`; `horizontal` or `vertical`; or `down-right`,
    /// `down-left`, `up-right` or `up-left`. Null for the kind's default.
    pub direction: Option<String>,
}

/// A stretch of text with formatting of its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent marks of the text, each as its author set it"
)]
pub struct TextMark {
    /// Its first character, counted in characters from 0.
    pub start: usize,
    /// The character after its last.
    pub end: usize,
    /// Bold.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    /// Italic.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    /// Underlined.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    /// Struck through.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub strike: bool,
}

/// An entry's slides (`service.entry_slides`), as they would show live.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EntrySlides {
    /// Each slide's plain text.
    pub slides: Vec<String>,
    /// For each slide, where its text is raised or lowered (superscript or
    /// subscript, such as verse numbers and footnote letters): each part's
    /// first character and the one after its last. Empty when no slide has
    /// any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raised: Vec<Vec<[usize; 2]>>,
    /// Each slide's speaker notes (a presentation's, as its author wrote
    /// them), as plain text with a line for each paragraph, a bulleted or
    /// numbered one after its bullet or number: one for each
    /// slide, empty for a slide without. Empty when no slide has any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Where each slide's notes are bold, italic, underlined or struck
    /// through: one list for each slide, as `notes` has. Empty when no
    /// slide's notes have any formatting.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes_marks: Vec<Vec<TextMark>>,
    /// The sections they come from, as `live.state` lists them.
    pub sections: Vec<LiveSection>,
}

/// A Bible passage in a service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EntryPassage {
    /// The library's Bible, by id.
    pub bible: String,
    /// The reference, as typed.
    pub reference: String,
    /// How its verses go on its slides, or null for the default.
    #[serde(default)]
    pub verse_layout: Option<VerseLayout>,
    /// A second Bible whose words go under the first's, by id.
    #[serde(default)]
    pub second_bible: Option<String>,
}

/// A song's use in a CCLI usage report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CcliSongUsage {
    /// The song's title, as it was last shown.
    pub title: String,
    /// Its CCLI song number.
    pub ccli: String,
    /// Its authors, as they were last shown.
    pub authors: Vec<String>,
    /// Its copyright line, if it has one.
    pub copyright: Option<String>,
    /// On how many days it was shown.
    pub times: usize,
    /// The last day it was shown, `YYYY-MM-DD`.
    pub last: String,
}

/// How many times to report for a song, in place of the log's count
/// (`ccli.export_usage`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CcliTimes {
    /// The song's CCLI song number.
    pub ccli: String,
    /// The times to report; 0 leaves the song out.
    pub times: usize,
}

/// The songs with CCLI numbers shown on this computer
/// (`ccli.usage_report`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CcliUsage {
    /// The first day counted, `YYYY-MM-DD`, or null for the start of the
    /// log.
    pub first_day: Option<String>,
    /// The last day counted.
    pub last_day: String,
    /// This computer's church licence number, if one is set.
    pub licence: Option<String>,
    /// Each song, by title.
    pub songs: Vec<CcliSongUsage>,
}

/// A token an MCP client uses to reach Opal (`mcp.access`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct McpToken {
    /// Its id; `local` is this computer's own.
    pub id: String,
    /// Who or what it is for, such as "Worship leader's iPad".
    pub label: String,
    /// What it allows.
    pub scope: crate::Scope,
    /// Whether it works only on this computer (127.0.0.1), as the `local`
    /// token does.
    pub this_computer_only: bool,
}

/// Who may use Opal's MCP server (`mcp.access`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct McpAccess {
    /// Whether other computers on the network can connect.
    pub network: bool,
    /// The addresses other computers use, such as
    /// `http://192.168.1.20:7311/mcp`, while the network is on.
    pub addresses: Vec<String>,
    /// The tokens, this computer's first.
    pub tokens: Vec<McpToken>,
}

/// What a client needs to connect with a new token. Never part of the
/// API: only Opal's own interface reads it (`CoreHandle::mcp_pairing`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct McpPairing {
    /// The token's id.
    pub id: String,
    /// The address to connect to: the network address when the network is
    /// on, otherwise this computer's.
    pub url: String,
    /// The token itself. Shown only for a few minutes after it is made.
    pub token: String,
}

/// Reads `editor_splits`, leaving out dividers Opal doesn't have (any
/// longer), so one stale name never costs the rest of the settings.
fn known_editor_splits<'de, D>(
    deserializer: D,
) -> Result<std::collections::BTreeMap<crate::EditorSplit, u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::IntoDeserializer;
    let all = std::collections::BTreeMap::<String, u32>::deserialize(deserializer)?;
    Ok(all
        .into_iter()
        .filter_map(|(name, width)| {
            let name: serde::de::value::StringDeserializer<serde::de::value::Error> =
                name.into_deserializer();
            crate::EditorSplit::deserialize(name)
                .ok()
                .map(|split| (split, width))
        })
        .collect())
}

/// This computer's settings (`settings.get`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent on and off settings, each in the file as it is"
)]
pub struct Settings {
    /// The church's CCLI licence number, or null when none is set.
    pub ccli_licence: Option<String>,
    /// The name recorded with each item this computer adds or changes, in
    /// every library (`settings.set_contributor_name`), or null for none.
    #[serde(default)]
    pub contributor_name: Option<String>,
    /// The file the church logo was taken from, or null when none is set.
    /// Opal keeps its own copy, so the logo still shows if this file moves.
    #[serde(default)]
    pub logo: Option<String>,
    /// The logo's name as Settings shows it (the media item it was chosen
    /// from), or null for the file's name.
    #[serde(default)]
    pub logo_name: Option<String>,
    /// Start with nothing open, rather than reopening the last library and
    /// service (`settings.set_reopen`).
    #[serde(default)]
    pub start_empty: bool,
    /// The library folder open last, reopened at start.
    #[serde(default)]
    pub last_library: Option<String>,
    /// Every library folder opened or made on this computer, in that
    /// order (`library.list`).
    #[serde(default)]
    pub libraries: Vec<String>,
    /// The service file open last (once saved), reopened at start with
    /// its library.
    #[serde(default)]
    pub last_service: Option<String>,
    /// The service files opened or saved most recently, newest first, for
    /// Recent services.
    #[serde(default)]
    pub recent_services: Vec<String>,
    /// Each output's own theme and safe area, by output id. Outputs not
    /// listed use the item's theme and no safe area.
    #[serde(default)]
    pub outputs: std::collections::BTreeMap<OutputId, OutputSettings>,
    /// The columns each library tab shows, where they have been chosen
    /// (`library.set_columns`). Tabs not listed show their defaults.
    #[serde(default)]
    pub library_columns: std::collections::BTreeMap<crate::LibraryTab, Vec<String>>,
    /// The tabs shown as a grid of thumbnails (`library.set_view`). Tabs
    /// not listed are lists.
    #[serde(default)]
    pub library_views: std::collections::BTreeMap<crate::LibraryTab, crate::LibraryView>,
    /// Defaults for each kind of item (`settings.set_defaults`).
    #[serde(default)]
    pub defaults: ItemDefaults,
    /// The sound output videos and sound play through, by name; null for
    /// the computer's default (`settings.set_sound_output`).
    #[serde(default)]
    pub sound_output: Option<String>,
    /// The sound output media in Preview plays through, by name; null for
    /// the computer's default (`settings.set_sound_output` with `role`
    /// `preview`).
    #[serde(default)]
    pub preview_sound_output: Option<String>,
    /// Keyboard shortcuts changed from their defaults, by command id: the
    /// keys in Opal's notation (`Mod+Shift+Z`), or none for no keys
    /// (`settings.set_shortcuts`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub shortcuts: std::collections::BTreeMap<String, Vec<String>>,
    /// Section colours changed from Opal's own, by section type (`verse`,
    /// `chorus`…) as `#rrggbb` (`settings.set_section_colours`). The
    /// editor, Preview, Live and the service show each section in its
    /// type's colour.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub section_colours: std::collections::BTreeMap<String, String>,
    /// How the logo fills the screen when blanked to it
    /// (`settings.set_logo_look`).
    #[serde(default, skip_serializing_if = "LogoFit::is_cover")]
    pub logo_fit: LogoFit,
    /// The colour around a logo that doesn't cover the screen, `#RRGGBB`;
    /// null for white.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_background: Option<String>,
    /// Light or dark for Opal's windows (`settings.set_appearance`).
    #[serde(default, skip_serializing_if = "Appearance::is_system")]
    pub appearance: Appearance,
    /// What the running order printed last showed
    /// (`service.print_order` and `service.export_order` keep it).
    #[serde(default, skip_serializing_if = "PrintOptions::is_default")]
    pub print: PrintOptions,
    /// Whose theme wins on this computer (`settings.set_theme_level`).
    #[serde(default, skip_serializing_if = "ThemeLevel::is_item")]
    pub theme_level: ThemeLevel,
    /// How chords are shown and typed (`settings.set_chords`).
    #[serde(default, skip_serializing_if = "ChordSettings::is_default")]
    pub chords: ChordSettings,
    /// The CCLI usage log is off (`ccli.set_tracking`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub usage_off: bool,
    /// How Opal works with OBS on this computer.
    #[serde(default)]
    pub obs: ObsSettings,
    /// How Opal works with NDI on this computer.
    #[serde(default, skip_serializing_if = "NdiSettings::is_default")]
    pub ndi: NdiSettings,
    /// Each plugin's on/off and settings, by plugin id. Kept for plugins
    /// that aren't installed, so settings brought from another computer
    /// apply once the plugin is added.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub plugins: std::collections::BTreeMap<String, crate::PluginChoice>,
    /// How Preview and Live behave as the operator works
    /// (`settings.set_live_behaviour`).
    #[serde(default)]
    pub live: LiveBehaviour,
    /// Whether the first-run setup has been finished or skipped
    /// (`settings.finish_setup`).
    #[serde(default)]
    pub setup_done: bool,
    /// The tours of the interface taken to the end (`app.end_tour`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tours_done: Vec<Tour>,
    /// Alert messages saved to show again (`alerts.save`), in the order
    /// they were added.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<crate::SavedAlert>,
    /// How alerts look and how long they stay
    /// (`settings.set_alert_style`).
    #[serde(default, skip_serializing_if = "crate::AlertStyle::is_default")]
    pub alert_style: crate::AlertStyle,
    /// How Opal's own windows behave (`settings.set_general`).
    #[serde(default, skip_serializing_if = "GeneralSettings::is_default")]
    pub general: GeneralSettings,
    /// Whether text fields check spelling, and in which language
    /// (`settings.set_spelling`).
    #[serde(default, skip_serializing_if = "SpellingSettings::is_default")]
    pub spelling: SpellingSettings,
    /// The optional language model that tidies songs read from copied
    /// text (`settings.set_language_model`). Off unless turned on.
    #[serde(
        default,
        skip_serializing_if = "crate::LanguageModelSettings::is_default"
    )]
    pub language_model: crate::LanguageModelSettings,
    /// The panel arrangements kept on this computer: the operator's own and
    /// Opal's as last left (`layout.apply_preset`).
    #[serde(default)]
    pub layout_presets: crate::LayoutPresets,
    /// The operator turned off Automatic numbering in the song editor's
    /// section menu (`editor.toggle_section_numbering`): new sections go in
    /// without a number. It starts on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sections_unnumbered: bool,
    /// The operator turned off Lock panels (`layout.set_locked`): the
    /// operator window's panels can be moved and closed. They start
    /// locked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub panels_unlocked: bool,
    /// Remote control is on (`settings.set_remote_control`): the MCP
    /// server runs, for assistants and remotes. It starts off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remote_control: bool,
    /// The operator turned off Keep pointer off output screens
    /// (`output.set_keep_pointer_off`). It starts on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pointer_free: bool,
    /// The operator hid the Service panel's planned start times
    /// (`service.toggle_times`). They start shown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub service_times_hidden: bool,
    /// Where the editor window's dividers have been moved to
    /// (`layout.set_editor_split`): each column's width in logical pixels.
    /// Dividers not listed are where they start; ones Opal doesn't know
    /// are dropped.
    #[serde(
        default,
        skip_serializing_if = "std::collections::BTreeMap::is_empty",
        deserialize_with = "known_editor_splits"
    )]
    pub editor_splits: std::collections::BTreeMap<crate::EditorSplit, u32>,
    /// The screen shapes the theme editor shows beside 16:9
    /// (`layout.set_theme_shapes`), such as `4:3`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub theme_shapes: Vec<String>,
    /// How presentations are shown (`settings.set_presentations`).
    #[serde(default, skip_serializing_if = "PresentationSettings::is_default")]
    pub presentations: PresentationSettings,
    /// The Bibles chosen in the Bible panel, selected again at start
    /// (`settings.set_bible_choice`).
    #[serde(default, skip_serializing_if = "BibleChoice::is_default")]
    pub bible_choice: Box<BibleChoice>,
}

/// The Bibles chosen in the Bible panel on this computer, by Bible id
/// (`settings.set_bible_choice`). One no longer in the library is ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BibleChoice {
    /// The Bible chosen last; null when none has been chosen.
    #[serde(default)]
    pub bible: Option<String>,
    /// The second Bible shown beside it; null for none.
    #[serde(default)]
    pub second_bible: Option<String>,
}

impl BibleChoice {
    /// Whether nothing has been chosen.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// How Opal's own windows behave on this computer
/// (`settings.set_general`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is an independent on/off setting the operator sees"
)]
pub struct GeneralSettings {
    /// How many services Opal Presenter › Recent services lists, 0 to 20.
    pub recent_services: u8,
    /// The library searches as each letter is typed; when off, it searches
    /// when Return is pressed.
    pub search_as_you_type: bool,
    /// Quitting asks first while something is live on the audience
    /// outputs.
    pub confirm_quit: bool,
    /// Opal checks for a newer version when it starts
    /// (`app.check_for_updates`), and says if there is one.
    pub check_for_updates: bool,
    /// Opal checks for newer versions of plugins once a day
    /// (`plugin.check_updates`). Off by default.
    pub check_plugin_updates: bool,
    /// The commands for making plugins show in the command palette and
    /// over MCP. Off by default.
    pub developer_mode: bool,
    /// How many seconds a message that isn't an error stays at the top of
    /// the window, from 2 to 60. Errors stay until they are dismissed.
    pub message_seconds: u8,
    /// Windows 11 draws its Mica backdrop behind the windows' title bar,
    /// menu bar, rail, status bar and the gaps between panels. Turn it off
    /// if those show black (some graphics drivers drop the transparency).
    /// Other systems ignore it.
    pub window_backdrop: bool,
}

impl GeneralSettings {
    /// The most services Opal Presenter › Recent services lists.
    pub const MAX_RECENT_SERVICES: u8 = 20;
    /// The shortest and longest times a message stays, in seconds.
    pub const MESSAGE_SECONDS: std::ops::RangeInclusive<u8> = 2..=60;

    /// Whether these are the defaults.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            recent_services: 10,
            search_as_you_type: true,
            confirm_quit: true,
            check_for_updates: true,
            check_plugin_updates: false,
            developer_mode: false,
            message_seconds: 10,
            window_backdrop: true,
        }
    }
}

/// What `app.check_for_updates` found: this copy's version and the newest
/// release's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UpdateCheck {
    /// This copy's version, such as `1.0.0`.
    pub current: String,
    /// The newest release's version, such as `1.1.0`.
    pub latest: String,
    /// The newest release is newer than this copy.
    pub newer: bool,
    /// The newest release's page, where it can be downloaded
    /// (`app.open_download_page` opens it).
    pub url: String,
}

/// The crash reports nobody has seen (`app.crash_reports`), newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrashReports {
    /// The reports.
    pub reports: Vec<CrashReport>,
}

/// One bug that stopped something in Opal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CrashReport {
    /// The report's id, for `app.show_crash_report` and
    /// `app.dismiss_crash_reports`.
    pub id: String,
    /// When it happened, as an RFC 3339 time in UTC.
    pub when: String,
    /// What went wrong, as the code said it.
    pub problem: String,
    /// Where in Opal's code (`file:line:column`), when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// The whole report: the version, the computer's system, the problem
    /// and the stack, as plain text for a bug report.
    pub details: String,
}

/// Spell checking in text fields on this computer
/// (`settings.set_spelling`). Opal uses the computer's own spell checker
/// and its dictionaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SpellingSettings {
    /// Misspelt words are underlined in the song and slides editor's words
    /// and in notes, copyright and alert text.
    pub on: bool,
    /// The language words are checked in, as a tag from
    /// `spelling.languages` (such as `en-AU`); null for the computer's
    /// own language.
    pub language: Option<String>,
}

impl SpellingSettings {
    /// Whether these are the defaults.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for SpellingSettings {
    fn default() -> Self {
        Self {
            on: true,
            language: None,
        }
    }
}

/// A language the computer's spell checker has a dictionary for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SpellingLanguage {
    /// Its tag, such as `en-AU`, for `settings.set_spelling`.
    pub tag: String,
    /// Its name, such as “English (Australia)”, in the computer's language
    /// where the system can say; otherwise the tag.
    pub name: String,
}

/// The computer's spell checker (`spelling.languages`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SpellingLanguages {
    /// Whether this computer has a spell checker Opal can use.
    pub available: bool,
    /// The language checked in when none is chosen, if the system says.
    pub system: Option<String>,
    /// Every language there is a dictionary for, by name.
    pub languages: Vec<SpellingLanguage>,
}

/// What importing a settings file would change (`settings.check_import`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SettingsImport {
    /// The settings that would change, by their names in `settings.get`
    /// (such as `shortcuts` or `alert_style`), in that order. Empty when
    /// the file holds the settings this computer already has.
    pub changed: Vec<String>,
}

/// What has gone live, for choosing an OBS scene.
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ObsMoment {
    /// A song.
    #[default]
    Song,
    /// A Bible passage.
    Scripture,
    /// Custom slides or a countdown.
    Slides,
    /// A picture, video, sound or live feed.
    Media,
    /// A presentation or web page.
    Presentation,
    /// The live output is blanked.
    Blank,
}

/// How Opal works with OBS (through obs-websocket 5) on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ObsSettings {
    /// Where obs-websocket listens, as `host:port` (OBS's default is
    /// `127.0.0.1:4455`); null when Opal doesn't use OBS.
    pub address: Option<String>,
    /// OBS is turned off (`settings.set_obs_enabled`): Opal doesn't
    /// connect, but keeps the rest for when it is turned on again.
    pub off: bool,
    /// Whether a password is set. The password itself is kept apart from
    /// the settings and is never shown.
    pub password_set: bool,
    /// A text source in OBS that shows the live slide's words, such as a
    /// lower third for the stream; null for none.
    pub text_source: Option<String>,
    /// The scene OBS switches to when each kind of thing goes live (or the
    /// output is blanked). Kinds not listed leave the scene as it is.
    pub scenes: std::collections::BTreeMap<ObsMoment, String>,
}

/// How the connection to OBS is doing (`obs.state`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ObsState {
    /// Whether Opal is connected to OBS.
    pub connected: bool,
    /// OBS's scenes, in its order.
    pub scenes: Vec<String>,
    /// The scene on air, if known.
    pub current: Option<String>,
    /// Why Opal isn't connected, if it tried.
    pub problem: Option<String>,
}

/// How Opal works with NDI (video and sound over the network) on this
/// computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct NdiSettings {
    /// NDI is turned on (`settings.set_ndi`). It starts off. Whether it is
    /// on stays with each computer: it isn't exported.
    pub on: bool,
    /// The audience stream (`output.set_ndi` with `ndi-audience`).
    pub audience: NdiStream,
    /// The stage display stream (`output.set_ndi` with `ndi-stage`).
    pub stage: NdiStream,
}

impl Default for NdiSettings {
    fn default() -> Self {
        Self {
            on: false,
            audience: NdiStream::audience(),
            stage: NdiStream::stage(),
        }
    }
}

/// One NDI stream Opal sends: the audience picture or the stage display,
/// with no window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct NdiStream {
    /// Whether it is sent, while NDI is on. It starts off. Whether it is
    /// on stays with each computer: it isn't exported.
    pub on: bool,
    /// What other apps list it as, after the computer's name.
    pub name: String,
    /// Its size.
    pub resolution: NdiResolution,
    /// Frames each second.
    pub frame_rate: NdiFrameRate,
    /// Sends the words without the theme's background, transparent around
    /// them, so a vision mixer can key them over cameras.
    pub transparent: bool,
    /// Sends the live media's sound with it.
    pub sound: bool,
}

impl Default for NdiStream {
    fn default() -> Self {
        Self::audience()
    }
}

impl NdiStream {
    /// The audience stream's defaults.
    #[must_use]
    pub fn audience() -> Self {
        Self {
            on: false,
            name: "Opal Presenter – Audience".to_owned(),
            resolution: NdiResolution::default(),
            frame_rate: NdiFrameRate::default(),
            transparent: false,
            sound: true,
        }
    }

    /// The stage display stream's defaults.
    #[must_use]
    pub fn stage() -> Self {
        Self {
            name: "Opal Presenter – Stage display".to_owned(),
            sound: false,
            ..Self::audience()
        }
    }
}

/// How big an NDI stream is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum NdiResolution {
    /// The size of the screen its output covers (the audience screen or the
    /// stage display), or 1920 × 1080 while it covers none.
    #[serde(rename = "screen")]
    Screen,
    /// 1280 × 720.
    #[serde(rename = "1280x720")]
    Hd720,
    /// 1920 × 1080.
    #[default]
    #[serde(rename = "1920x1080")]
    Hd1080,
    /// 3840 × 2160.
    #[serde(rename = "3840x2160")]
    Uhd2160,
}

impl NdiResolution {
    /// Its width and height, or `None` for [`Self::Screen`].
    #[must_use]
    pub fn size(self) -> Option<(u32, u32)> {
        match self {
            Self::Screen => None,
            Self::Hd720 => Some((1280, 720)),
            Self::Hd1080 => Some((1920, 1080)),
            Self::Uhd2160 => Some((3840, 2160)),
        }
    }
}

/// How many frames an NDI stream sends each second.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum NdiFrameRate {
    /// 25.
    #[serde(rename = "25")]
    Fps25,
    /// 29.97 (30000/1001).
    #[serde(rename = "29.97")]
    Fps29_97,
    /// 30.
    #[default]
    #[serde(rename = "30")]
    Fps30,
    /// 50.
    #[serde(rename = "50")]
    Fps50,
    /// 59.94 (60000/1001).
    #[serde(rename = "59.94")]
    Fps59_94,
    /// 60.
    #[serde(rename = "60")]
    Fps60,
}

impl NdiFrameRate {
    /// Frames each second as a fraction: numerator and denominator.
    #[must_use]
    pub fn fraction(self) -> (u32, u32) {
        match self {
            Self::Fps25 => (25, 1),
            Self::Fps29_97 => (30_000, 1001),
            Self::Fps30 => (30, 1),
            Self::Fps50 => (50, 1),
            Self::Fps59_94 => (60_000, 1001),
            Self::Fps60 => (60, 1),
        }
    }
}

impl NdiSettings {
    /// Whether these are the defaults, which the settings file leaves out.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// What this computer has for NDI (`ndi.status`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NdiStatus {
    /// The NDI runtime's version, such as `6.2.1`, when it is installed.
    /// The runtime is installed by the person, never with Opal.
    pub runtime: Option<String>,
    /// Whether this copy of Opal can send and receive NDI: it plays video,
    /// and GStreamer's NDI plugin loaded (which needs the runtime).
    pub ready: bool,
    /// The streams being sent now (`ndi-audience`, `ndi-stage`).
    #[serde(default)]
    pub sending: Vec<OutputId>,
}

/// A web page about NDI (`ndi.open_website`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NdiPage {
    /// NDI's own site, ndi.video.
    #[default]
    About,
    /// Where to download the NDI runtime for this computer.
    Runtime,
}

/// What moving on from an item's last slide (or back from its first)
/// does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EndOfItem {
    /// Stay on the last slide (or the first).
    #[default]
    Stay,
    /// Go round to the first slide (or the last).
    Wrap,
    /// Show the next service item (or the last slide of the one before).
    /// Items not shown from the open service stay on their last slide.
    NextItem,
}

/// How the Preview and Live slide lists scroll as the current slide
/// changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SlideFollow {
    /// The lists stay where the operator scrolled them.
    Off,
    /// The current slide is kept in view.
    Current,
    /// The current slide and the one after it are kept in view, so the
    /// operator sees what shows next.
    #[default]
    Next,
    /// The current slide is put at the top of the list.
    Top,
    /// The current slide is put in the middle of the list.
    Middle,
}

/// How Preview and Live behave as the operator works, on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent on and off settings, each in the file as it is"
)]
pub struct LiveBehaviour {
    /// What moving on from the last slide (or back from the first) does.
    pub at_end: EndOfItem,
    /// Sending something live clears a blank (except blanking to the
    /// desktop). Off unless chosen: a blank stays until the operator
    /// clears it.
    pub unblank_on_go_live: bool,
    /// Choosing a live slide by clicking it clears a blank. Off unless
    /// chosen, as for going live.
    pub unblank_on_click: bool,
    /// When a service item goes live, the next one is put in Preview.
    pub preview_next: bool,
    /// Double-clicking a slide in Preview sends it live; otherwise it adds
    /// the item in Preview to the service.
    pub double_click_live: bool,
    /// Clicking a service item or a library song puts it in Preview;
    /// otherwise clicking only chooses it.
    pub click_previews: bool,
    /// How the Preview and Live slide lists scroll as slides change.
    pub follow: SlideFollow,
}

impl Default for LiveBehaviour {
    fn default() -> Self {
        Self {
            at_end: EndOfItem::Stay,
            unblank_on_go_live: false,
            unblank_on_click: false,
            preview_next: false,
            double_click_live: true,
            click_previews: true,
            follow: SlideFollow::Next,
        }
    }
}

/// An app that shows or converts presentations.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PresentationApp {
    /// Microsoft PowerPoint (macOS and Windows): shows PowerPoint files
    /// live, and converts them to pictures and PDFs.
    Powerpoint,
    /// Apple's Keynote (macOS): shows Keynote files, and PowerPoint files
    /// when PowerPoint is not used, live; converts them to pictures and
    /// PDFs.
    Keynote,
    /// LibreOffice (every system): converts Impress files, and PowerPoint
    /// files when no other app is used, to pictures and PDFs. It is run on
    /// its own, never shown.
    Libreoffice,
}

impl PresentationApp {
    /// Every app, in the order settings show them.
    pub const ALL: [Self; 3] = [Self::Powerpoint, Self::Keynote, Self::Libreoffice];
}

/// How presentations are shown on this computer
/// (`settings.set_presentations`). The PowerPoint settings apply to
/// presentations shown live in PowerPoint.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent on and off settings, each in the file as it is"
)]
pub struct PresentationSettings {
    /// Apps Opal does not use, even when they are installed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub apps_off: Vec<PresentationApp>,
    /// PowerPoint moves on by itself as each slide's own timings say, rather
    /// than waiting for the operator.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub slide_timings: bool,
    /// The slides of a presentation Opal draws wait for the operator,
    /// rather than moving on after the times its file sets. A
    /// presentation can say otherwise for itself
    /// (`library.set_presentation_timings`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub timings_off: bool,
    /// Speaker notes stay hidden beside the slides in Preview and Live.
    /// A presentation can say otherwise for itself
    /// (`library.set_presentation_notes`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub notes_off: bool,
    /// PowerPoint shows its Presenter View (notes and the next slide) on the
    /// operator's screen while the slide show runs.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub presenter_view: bool,
    /// Choosing the slide already showing plays its next animation, if it
    /// has one left (PowerPoint on Windows).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub click_plays_builds: bool,
    /// PowerPoint chooses the screen for its slide show itself (from its Set
    /// Up Show settings), rather than Opal putting it on the main audience
    /// output's screen (PowerPoint on Windows).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub app_chooses_screen: bool,
}

impl PresentationSettings {
    /// Whether Opal may use `app`.
    #[must_use]
    pub fn uses(&self, app: PresentationApp) -> bool {
        !self.apps_off.contains(&app)
    }

    /// Whether these are the settings Opal starts with.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// One app for presentations and whether Opal can use it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PresentationAppInfo {
    /// The app.
    pub app: PresentationApp,
    /// It is installed on this computer (and this system can use it).
    pub installed: bool,
    /// Opal may use it (`settings.set_presentations`).
    pub used: bool,
}

/// The answer to `settings.presentation_apps`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PresentationApps {
    /// Every app Opal knows, installed or not.
    pub apps: Vec<PresentationAppInfo>,
}

/// How the logo fills the screen (`settings.set_logo_look`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LogoFit {
    /// Covers the screen, cropped where its shape differs.
    #[default]
    Cover,
    /// All of it, as large as fits, with the background colour around it.
    Contain,
    /// Stretched to the screen's shape.
    Stretch,
}

impl LogoFit {
    /// Whether this is the default.
    #[must_use]
    pub fn is_cover(&self) -> bool {
        *self == Self::Cover
    }
}

/// A tour of the interface: a few stops, each pointing at part of the
/// window with a line about it (`app.start_tour`).
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Tour {
    /// The main window: the search, layouts, library, service, Preview,
    /// Live, Settings and Help.
    #[default]
    MainWindow,
    /// Finding a Bible passage and showing it.
    Bibles,
}

impl Tour {
    /// Every tour, in the order Help lists them.
    pub const ALL: [Self; 2] = [Self::MainWindow, Self::Bibles];

    /// The tour's id, as the API spells it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MainWindow => "main_window",
            Self::Bibles => "bibles",
        }
    }
}

/// What a printed running order shows (`service.print_order`,
/// `service.export_order` and `service.preview_order`). The choices made
/// last are kept on this computer (`print` in `settings.get`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is one of the print dialog's own switches"
)]
pub struct PrintOptions {
    /// The service's title, date, start and planned length at the top of
    /// the first page, and its title at the top of the others.
    pub header: bool,
    /// Each page's number at its foot (“Page 1 of 2”).
    pub page_numbers: bool,
    /// When each entry starts, down the left, when the service has any
    /// planned times.
    pub start_times: bool,
    /// Each entry's planned length, on the right.
    pub lengths: bool,
    /// The operator's notes under each entry.
    pub notes: bool,
    /// Each item's words, slide by slide.
    pub words: bool,
    /// With the words: each section's name (“Verse 1”, “Chorus”) above
    /// its first slide.
    pub sections: bool,
    /// The icon of what each entry is (a song, a video…) beside its title.
    pub icons: bool,
    /// A small picture of each picture, video and presentation.
    pub thumbnails: bool,
    /// A thin line between entries.
    pub dividers: bool,
    /// Colour for headings, icons and section names; false prints in
    /// black and greys. Colours are darkened where needed to read well on
    /// white paper.
    pub colour: bool,
    /// The paper's size.
    pub paper: PaperSize,
}

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            header: true,
            page_numbers: true,
            start_times: true,
            lengths: true,
            notes: true,
            words: false,
            sections: true,
            icons: true,
            thumbnails: false,
            dividers: true,
            colour: true,
            paper: PaperSize::A4,
        }
    }
}

impl PrintOptions {
    /// Whether these are the defaults.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A sheet of paper.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PaperSize {
    /// A4, 210 × 297 mm.
    #[default]
    A4,
    /// US Letter, 8½ × 11 inches.
    Letter,
}

/// Light or dark, for Opal's own windows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// As the computer is set.
    #[default]
    System,
    /// Light.
    Light,
    /// Dark.
    Dark,
}

impl Appearance {
    /// Whether this is the computer's own.
    #[must_use]
    pub fn is_system(&self) -> bool {
        *self == Self::System
    }
}

/// What a live feed shows (`LiveItem::feed_kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FeedKind {
    /// A camera or capture device on this computer.
    Camera,
    /// A network stream.
    Stream,
    /// An NDI source.
    Ndi,
}

/// What a theme's background is (`theme.set_background`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ThemeBackground {
    /// A plain colour.
    #[default]
    Colour,
    /// A linear or radial gradient.
    Gradient,
    /// A picture.
    Picture,
    /// A video, looping.
    Video,
    /// A live feed: a camera or capture device, or a network stream.
    Feed,
    /// Nothing: transparent, for keying over cameras.
    Transparent,
}

impl ThemeBackground {
    /// Its name in the theme format and in commands.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Colour => "colour",
            Self::Gradient => "gradient",
            Self::Picture => "picture",
            Self::Video => "video",
            Self::Feed => "feed",
            Self::Transparent => "transparent",
        }
    }
}

/// Whose theme wins (`settings.set_theme_level`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ThemeLevel {
    /// Each item's own theme, then the service's, then the library's
    /// default.
    #[default]
    Item,
    /// The service's theme wins over items' own themes.
    Service,
    /// The library's default theme wins over services' and items' own
    /// themes.
    Global,
}

impl ThemeLevel {
    /// Whether this is the usual item level.
    #[must_use]
    pub fn is_item(&self) -> bool {
        *self == Self::Item
    }
}

/// How chord names are written (`settings.set_chords`). Files always hold
/// English names; this changes how chords are shown (in the editor and on
/// stage displays) and how chords typed in the editor are read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChordNotation {
    /// C D E F G A B, with # and b: `Bb`, `F#m`.
    #[default]
    English,
    /// As English, except that B natural is H and B flat is B: `Hm7`, `B`.
    German,
    /// Do Re Mi Fa Sol La Si, with # and b: `Lam`, `Sib`, `Re/Fa#`.
    NeoLatin,
}

/// How Opal shows chords on this computer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ChordSettings {
    /// The notation chords are shown and typed in.
    #[serde(default)]
    pub notation: ChordNotation,
    /// Chords are left out of the song editor's words, so the words read
    /// cleanly. They are kept, and move with their words as the words are
    /// changed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden_in_editor: bool,
}

impl ChordSettings {
    /// Whether these are Opal's usual settings.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Something the editor is asked to do to the item open in it
/// (`editor.transpose_up`, `editor.transpose_down`,
/// `editor.insert_copyright`, the `loop.*` commands). The editor makes the
/// change to its unsaved copy of the item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum EditorRequest {
    /// Adds library items to the loop (`loop.add_items`).
    LoopAddItems {
        /// The items, in order.
        items: Vec<LoopItemChoice>,
        /// Where they go (0 is first), or null for the end.
        at: Option<usize>,
    },
    /// Takes items out of the loop (`loop.remove_items`).
    LoopRemoveItems {
        /// The loop's items, by id.
        items: Vec<String>,
    },
    /// Moves items to another place in the loop (`loop.move_items`).
    LoopMoveItems {
        /// The loop's items, by id.
        items: Vec<String>,
        /// Their new place, counted without them.
        to: usize,
    },
    /// Sets how long items show (`loop.set_timing`).
    LoopSetTiming {
        /// The loop's items, by id; empty with `all`.
        items: Vec<String>,
        /// The loop's Default, clearing every item's own time.
        all: bool,
        /// How long.
        time: LoopTime,
    },
    /// Sets the transition into items (`loop.set_transition`).
    LoopSetTransition {
        /// The loop's items, by id; empty with `all`.
        items: Vec<String>,
        /// The loop's Default, clearing every item's own transition.
        all: bool,
        /// The transition, or null for the Default (with `all`, each
        /// slide's own).
        transition: Option<EntryTransition>,
    },
    /// Puts items back to the loop's time and transition
    /// (`loop.reset_items`).
    LoopResetItems {
        /// The loop's items, by id.
        items: Vec<String>,
    },
    /// Sets the loop's rounds (`loop.set_repeat`).
    LoopSetRepeat {
        /// How many rounds, or null for ever.
        times: Option<u32>,
        /// What shows after the last.
        then: LoopEnd,
    },
    /// Changes one item's pages, sound or ending (`loop.set_item`).
    LoopSetItem {
        /// The loop's item, by id.
        item: String,
        /// A presentation's pages (`1-3,5`); empty for every page; null
        /// leaves them.
        pages: Option<String>,
        /// A video's sound; null leaves it.
        sound: Option<bool>,
        /// A countdown ends the loop; null leaves it.
        ends_loop: Option<bool>,
    },
    /// Transposes the song, or one arrangement's key.
    Transpose {
        /// Semitones up (down when negative).
        semitones: i32,
        /// The arrangement whose key moves, or null for the whole song.
        arrangement: Option<String>,
    },
    /// Puts © at the start of the copyright (unless it starts with one),
    /// and the cursor after it.
    InsertCopyright,
    /// Changes how slides look (`editor.change_slide`).
    ChangeSlide {
        /// What the change is for.
        scope: SlideScope,
        /// The changes, as one level of an item's changes to its theme,
        /// plus `words`.
        changes: serde_json::Value,
        /// The section's id, or null for the cursor's.
        section: Option<String>,
        /// The slide's index, or null for the cursor's.
        slide: Option<usize>,
    },
    /// Takes away the changes to how slides look (`editor.reset_slide`).
    ResetSlide {
        /// What to reset.
        scope: SlideScope,
        /// The section's id, or null for the cursor's.
        section: Option<String>,
        /// The slide's index, or null for the cursor's.
        slide: Option<usize>,
    },
    /// Takes away the changes in one group of the slide's look
    /// (`editor.reset_group`).
    ResetGroup {
        /// Which slides.
        scope: SlideScope,
        /// The group.
        group: SlideGroup,
        /// The section's id, or null for the cursor's.
        section: Option<String>,
        /// The slide's index, or null for the cursor's.
        slide: Option<usize>,
    },
    /// Puts one group of the theme editor's settings back as a new theme
    /// has them (`theme.reset_group`).
    ResetThemeGroup {
        /// The group.
        group: ThemeGroup,
        /// The text layer, for a group of a layer's settings, or null for
        /// the one the Text page shows.
        layer: Option<String>,
    },
}

/// A group of the song and slides editor's slide settings whose values can
/// differ from the Theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SlideGroup {
    /// The box the words sit in: its anchor, size, margins, rotation and
    /// opacity.
    #[default]
    TextBox,
    /// The words' font, size, colour, capitals, paragraph, outline and
    /// shadow.
    Typography,
    /// The words' outline: whether it shows, its width and its colour.
    Outline,
    /// The words' shadow: whether it shows, its colour, offset and blur.
    Shadow,
    /// The slide's background.
    Background,
    /// Effects on the background: blur, brightness, contrast, saturation
    /// and greyscale.
    Effects,
    /// Whether the slide's footer shows.
    Footer,
    /// The slide's layout.
    Slide,
    /// The transition into the slide.
    Transition,
}

impl SlideGroup {
    /// Every group, in the order the editor's ribbon shows them.
    pub const ALL: [Self; 9] = [
        Self::TextBox,
        Self::Typography,
        Self::Outline,
        Self::Shadow,
        Self::Background,
        Self::Effects,
        Self::Footer,
        Self::Slide,
        Self::Transition,
    ];

    /// The group's name as the editor writes it (`text-box`…).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::TextBox => "text-box",
            Self::Typography => "typography",
            Self::Outline => "outline",
            Self::Shadow => "shadow",
            Self::Background => "background",
            Self::Effects => "effects",
            Self::Footer => "footer",
            Self::Slide => "slide",
            Self::Transition => "transition",
        }
    }

    /// The group named `name` (`text-box`…).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.name() == name)
    }
}

/// A group of the theme editor's settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ThemeGroup {
    /// The background: a colour, gradient, picture or video.
    #[default]
    Background,
    /// A text layer's font, weight, size, colour and capitals.
    Font,
    /// A text layer's alignment, line spacing and letter spacing.
    Paragraph,
    /// A text layer's outline.
    Outline,
    /// A text layer's shadow.
    Shadow,
    /// How a text layer's words fit its box.
    Fitting,
    /// Where a text layer's box sits, and its size.
    Position,
    /// The transition between slides.
    Transition,
}

impl ThemeGroup {
    /// Every group, in the order the theme editor shows them.
    pub const ALL: [Self; 8] = [
        Self::Background,
        Self::Font,
        Self::Paragraph,
        Self::Outline,
        Self::Shadow,
        Self::Fitting,
        Self::Position,
        Self::Transition,
    ];

    /// The group's name as the editor writes it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Font => "font",
            Self::Paragraph => "paragraph",
            Self::Outline => "outline",
            Self::Shadow => "shadow",
            Self::Fitting => "fitting",
            Self::Position => "position",
            Self::Transition => "transition",
        }
    }

    /// The group named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.name() == name)
    }

    /// Whether it is a group of one text layer's settings.
    #[must_use]
    pub const fn is_text(self) -> bool {
        !matches!(self, Self::Background | Self::Transition)
    }
}

/// Which slides a change to how they look is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SlideScope {
    /// One slide.
    #[default]
    Slide,
    /// Every slide of one section.
    Section,
    /// Every slide of the item.
    Item,
}

/// How a Bible passage's verses go on its slides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerseLayout {
    /// Each verse on a slide of its own.
    VersePerSlide,
    /// Each verse on a line of its own, as many whole verses on a slide
    /// as fit.
    VersePerLine,
    /// The verses run on as one paragraph, filling each slide; a verse
    /// may carry on onto the next slide.
    Continuous,
    /// The verses run on as one paragraph, as many whole verses on a
    /// slide as fit.
    #[default]
    ContinuousWholeVerses,
}

impl VerseLayout {
    /// Every layout, in the order the choices list them.
    pub const ALL: [Self; 4] = [
        Self::VersePerSlide,
        Self::VersePerLine,
        Self::Continuous,
        Self::ContinuousWholeVerses,
    ];

    /// Its name, as commands and files write it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::VersePerSlide => "verse_per_slide",
            Self::VersePerLine => "verse_per_line",
            Self::Continuous => "continuous",
            Self::ContinuousWholeVerses => "continuous_whole_verses",
        }
    }

    /// The layout called `name`, if there is one.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|layout| layout.name() == name)
    }

    /// Whether each verse is on a line of its own (rather than running on).
    #[must_use]
    pub const fn lines(self) -> bool {
        matches!(self, Self::VersePerSlide | Self::VersePerLine)
    }
}

/// Brackets around a Bible passage's verse numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VerseBrackets {
    /// Just the number: `16`.
    #[default]
    None,
    /// `(16)`.
    Round,
    /// `[16]`.
    Square,
    /// `{16}`.
    Curly,
}

/// Which names Bible books go by in references, on slides and in the Bible
/// panel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum BookNames {
    /// The names the Bible's own file gives them, in its language.
    #[default]
    Bible,
    /// Their names in the language Opal's interface is in.
    Application,
    /// Their English names.
    English,
}

/// The marks between the numbers of Bible references, read when they are
/// typed and written in those Opal shows. Each is a list of alternatives
/// separated by `|`, the first of them written; empty takes the default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ReferenceSeparators {
    /// Between chapter and verse (`3:16`). Default `:|.|v|verse|verses`.
    pub verse: String,
    /// Between the ends of a range (`16–18`). Default `–|-|to`.
    pub range: String,
    /// Between the parts of a list (`16, 18`). Default `,|and`.
    pub list: String,
    /// For the last verse of a chapter (`16-end`). Default `end`.
    pub end: String,
}

/// Defaults for each kind of item, on this computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent on and off settings, each in the file as it is"
)]
pub struct ItemDefaults {
    /// Bible passages: a raised number before each verse.
    pub verse_numbers: bool,
    /// Bible passages: how their verses go on their slides, where a
    /// passage doesn't say.
    pub verse_layout: VerseLayout,
    /// Bible passages: brackets around verse numbers.
    pub verse_brackets: VerseBrackets,
    /// Bible passages that cross chapters: the chapter number only where
    /// it changes (`3:36`, then `4:1`, `2`), rather than with every verse.
    pub new_chapters_only: bool,
    /// Bible references: the marks between their numbers.
    pub reference_separators: ReferenceSeparators,
    /// Bible references: which names books go by.
    pub book_names: BookNames,
    /// Custom slides added to a service move on by themselves after this
    /// many seconds, and go round again (announcements); null waits for the
    /// operator.
    pub slides_advance: Option<f64>,
    /// How long a new countdown runs, in seconds.
    pub countdown_seconds: u32,
    /// Songs: the words are shown in capitals on every screen. The songs
    /// themselves are unchanged.
    pub song_capitals: bool,
    /// Songs: a cover slide (the title, authors and copyright) before the
    /// words, for songs that don't choose for themselves.
    pub song_cover: bool,
    /// Songs and everything else with a copyright footer: what the footer
    /// says, as a template with fields in braces (`{title}`, `{authors}`,
    /// `{words}`, `{music}`, `{translation}`, `{copyright}`, `{ccli}`,
    /// `{songbook}`, `{licence}`), a line per line. A line with a field
    /// that has nothing to show is left out. Empty for Opal's standard
    /// footer. A theme's own footer template wins over it.
    pub song_footer: String,
    /// Bible passages' footer, as a template (`{passage}`, `{bible}`,
    /// `{abbreviation}`, `{attribution}`). Empty for Opal's standard one,
    /// the Bible's attribution line.
    #[serde(default)]
    pub bible_footer: String,
    /// Bible passages' reference line, for a theme's reference area (or
    /// first in the footer when it has none), as a template with the same
    /// fields as `bible_footer`. Empty for Opal's standard one, the
    /// reference and the Bible's abbreviation.
    #[serde(default)]
    pub bible_reference: String,
    /// Songs: saving a song changes it in the open service too, and in
    /// Preview and Live when they show it. When off, the open service
    /// keeps the words its entries had.
    pub update_service_on_edit: bool,
    /// What new services are called, with placeholders for their date and
    /// time (see `settings.set_defaults`).
    pub service_name: String,
    /// The day services are usually on, which new services are dated.
    pub service_day: ServiceDay,
    /// The time services usually start, `HH:MM` (24-hour).
    pub service_time: String,
    /// The transition when one item replaces another live, unless the
    /// service entry chooses its own; null for the new item's theme's own.
    #[serde(default)]
    pub item_transition: Option<EntryTransition>,
    /// The folder services are saved in and opened from to begin with;
    /// empty for the Documents folder.
    #[serde(default)]
    pub service_folder: String,
}

/// The standard name for new services, such as "Sunday 6 December,
/// morning".
pub const DEFAULT_SERVICE_NAME: &str = "{weekday} {date} {time}";

/// The day services are usually on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ServiceDay {
    /// Monday.
    Monday,
    /// Tuesday.
    Tuesday,
    /// Wednesday.
    Wednesday,
    /// Thursday.
    Thursday,
    /// Friday.
    Friday,
    /// Saturday.
    Saturday,
    /// Sunday.
    #[default]
    Sunday,
    /// The day the service is made, at the time it is made.
    Today,
}

impl ServiceDay {
    /// Every choice, Monday first.
    pub const ALL: [Self; 8] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
        Self::Today,
    ];
}

impl Default for ItemDefaults {
    fn default() -> Self {
        Self {
            verse_numbers: true,
            verse_layout: VerseLayout::ContinuousWholeVerses,
            verse_brackets: VerseBrackets::None,
            new_chapters_only: true,
            reference_separators: ReferenceSeparators::default(),
            book_names: BookNames::Bible,
            slides_advance: None,
            countdown_seconds: 300,
            song_capitals: false,
            song_cover: false,
            song_footer: String::new(),
            bible_footer: String::new(),
            bible_reference: String::new(),
            update_service_on_edit: true,
            service_name: DEFAULT_SERVICE_NAME.to_owned(),
            service_day: ServiceDay::Sunday,
            service_time: "09:00".to_owned(),
            item_transition: None,
            service_folder: String::new(),
        }
    }
}

impl Settings {
    /// The columns `tab` shows: those chosen, or its defaults.
    #[must_use]
    pub fn columns(&self, tab: crate::LibraryTab) -> Vec<String> {
        self.library_columns.get(&tab).cloned().unwrap_or_else(|| {
            tab.default_columns()
                .iter()
                .map(|column| (*column).to_owned())
                .collect()
        })
    }
}

/// One output's settings on this computer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OutputSettings {
    /// A theme this output always uses instead of the item's (a stage
    /// display, a lobby screen), by id; null to use the item's theme.
    #[serde(default)]
    pub theme: Option<String>,
    /// How much of each edge to keep clear (projector overscan, the edges
    /// of an LED wall), as fractions of the output's width and height.
    #[serde(default)]
    pub safe_area: SafeAreaInsets,
    /// A stage display: shows the live slide with its chords, the next
    /// slide and the time, for the people on stage. Uses the output's own
    /// theme if it has one, otherwise Opal's stage theme.
    #[serde(default)]
    pub stage: bool,
    /// The part of its monitor the output covers (for an LED wall driven
    /// by part of a screen), or null for the whole monitor.
    #[serde(default)]
    pub region: Option<OutputRegion>,
    /// Half of a fill and key pair for a vision mixer's keyer, or null for
    /// an ordinary output.
    #[serde(default)]
    pub keying: Option<Keying>,
}

/// Which half of a fill and key pair an output is. Both leave out the
/// theme's background (and any video), so only the words and shapes over
/// it are keyed over the mixer's picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Keying {
    /// The picture: what to show where the key is white.
    Fill,
    /// The key: white where the picture is, black elsewhere.
    Key,
}

/// Part of a monitor, as fractions of its width and height from its top
/// left.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OutputRegion {
    /// From the left edge.
    pub x: f64,
    /// From the top edge.
    pub y: f64,
    /// Across.
    pub width: f64,
    /// Down.
    pub height: f64,
}

impl OutputRegion {
    /// Whether it is a part of a monitor: inside it, and at least a
    /// twentieth of it each way.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let fits = |start: f64, size: f64| {
            start.is_finite()
                && size.is_finite()
                && start >= 0.0
                && size >= 0.05
                && start + size <= 1.0 + 1e-9
        };
        fits(self.x, self.width) && fits(self.y, self.height)
    }
}

/// Insets from each edge, as fractions of the output's width (left and
/// right) or height (top and bottom), from 0 to 0.45.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SafeAreaInsets {
    /// From the top edge.
    #[serde(default)]
    pub top: f64,
    /// From the right edge.
    #[serde(default)]
    pub right: f64,
    /// From the bottom edge.
    #[serde(default)]
    pub bottom: f64,
    /// From the left edge.
    #[serde(default)]
    pub left: f64,
}

/// The item whose slides are loaded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LiveItem {
    /// The path it was loaded from.
    pub path: String,
    /// Its title.
    pub title: String,
    /// The variation shown, or null when the item has none.
    pub variation: Option<String>,
    /// The languages shown: the main one first. Empty when the item does
    /// not say what language it is in.
    pub languages: Vec<String>,
    /// The sections in the order shown, one entry each time a section
    /// appears (a repeated chorus appears twice).
    #[serde(default)]
    pub sections: Vec<LiveSection>,
    /// The title of the theme it is shown with, or null for Opal's
    /// built-in theme.
    #[serde(default)]
    pub theme: Option<String>,
    /// Whether it plays (a video or sound), so `live.control_media`
    /// applies.
    #[serde(default)]
    pub plays: bool,
    /// Whether it is a web page with a video Opal can control (a YouTube
    /// video's page): `live.control_media` plays, pauses and restarts it,
    /// though how far it has got isn't known.
    #[serde(default)]
    pub page_media: bool,
    /// For a live feed: the camera or capture device's name, the stream's
    /// address, or the NDI source's name (empty when it names none). Null
    /// for anything else.
    #[serde(default)]
    pub feed: Option<String>,
    /// For a live feed: what `feed` names. Null for anything else, or a
    /// feed that names nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feed_kind: Option<FeedKind>,
    /// A song's tracks (backing, guide, rehearsal), by name; empty names
    /// for tracks without one. `live.play_track` plays one.
    #[serde(default)]
    pub tracks: Vec<String>,
    /// The app showing it, for a presentation shown in its own app (such
    /// as `Keynote`). Moving through the slides moves the app's show, and
    /// the audience outputs step aside so the app's show can be seen.
    #[serde(default)]
    pub shown_in: Option<String>,
    /// The library item whose slides have thumbnails (`library.thumbnail`
    /// with each slide's index): a picture, a video or a presentation
    /// file. Null for anything else.
    #[serde(default)]
    pub pictured: Option<String>,
    /// The slides (from 0) of a presentation made in another app that
    /// play an animation on a click, so they take more than one press.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub animated: Vec<usize>,
    /// For a presentation Opal draws itself: how many clicks each slide's
    /// animations take, a count for each slide. Empty when no slide has
    /// any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub builds: Vec<usize>,
    /// For a presentation Opal draws itself: what each slide has that
    /// Opal doesn't draw (such as `chart`), a list for each slide, empty
    /// for a slide drawn in full. Empty when every slide is drawn in full.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undrawn: Vec<Vec<String>>,
    /// For a presentation Opal draws itself: the slides (from 0) that
    /// show as a picture an app made of them instead, because they have
    /// something Opal doesn't draw. Such a slide is whole, but still.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stand_ins: Vec<usize>,
    /// For a presentation Opal draws itself: the fonts it names that
    /// nothing here has, so Opal's own font shows in their place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts_missing: Vec<String>,
    /// It shows as it is, without an Opal theme: a presentation made in
    /// another app, a picture, video, sound, web page or live feed. It
    /// can't be given a theme, nor blanked to one
    /// (`live.blank_to_background`).
    #[serde(default)]
    pub without_theme: bool,
    /// For a loop: how long each of its slides shows, in order. Empty for
    /// anything else.
    #[serde(default)]
    pub loop_slides: Vec<LoopSlideTime>,
}

/// How long one of a loop's slides shows (`LiveItem.loop_slides`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LoopSlideTime {
    /// Seconds it shows, or null while that isn't known: a video whose
    /// length isn't known yet, or a countdown to a time of day.
    pub seconds: Option<f64>,
    /// It shows until it ends: a video or a countdown.
    #[serde(default)]
    pub until_end: bool,
}

/// What to do with the live video or sound (`live.control_media`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MediaAction {
    /// Carry on from where it was paused.
    #[default]
    Play,
    /// Stop where it is, holding the picture.
    Pause,
    /// Start again from the beginning (or its start point).
    Restart,
    /// Move to a point: `seconds` from its start point.
    Seek,
    /// Set how loud it is: `volume`, from 0 to 1.
    Volume,
    /// Go back to the start and hold there. Live, the output is blanked
    /// to black (unless already blanked); playing again shows it.
    Stop,
    /// Start again each time it reaches its end.
    Loop,
    /// Stop at its end (as it was before `loop`).
    Once,
}

/// Which sound output a setting is for (`settings.set_sound_output`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SoundRole {
    /// What the audience hears: live videos, sound and song tracks.
    #[default]
    Live,
    /// Media playing in Preview, for the operator only.
    Preview,
}

/// How far a video or sound has got (`media` in `live.state` and
/// `preview.state`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MediaProgress {
    /// Seconds played, from its start point.
    pub seconds: f64,
    /// How long it plays from its start point, in seconds, or null while
    /// not known (such as a stream).
    pub duration: Option<f64>,
    /// How loud it is, from 0 (silent) to 1.
    pub volume: f64,
    /// Whether it is paused.
    pub paused: bool,
    /// Whether it starts again each time it reaches its end.
    #[serde(default)]
    pub looped: bool,
}

impl LiveItem {
    /// The first slide of the section jump key `key` goes to, from the live
    /// slide `live`: the next matching section, going round to the start. A
    /// letter alone matches every section of its type; a number alone is a
    /// verse.
    #[must_use]
    pub fn find_section(&self, live: Option<usize>, key: &str) -> Option<usize> {
        let sections = &self.sections;
        let key = key.trim().to_uppercase();
        let key = if !key.is_empty() && key.chars().all(|c| c.is_ascii_digit()) {
            format!("V{key}")
        } else {
            key
        };
        let mut letters = key.chars();
        let letter_only = letters.next().is_some() && letters.next().is_none();
        let matches = |section: &&LiveSection| {
            if letter_only {
                section.key.starts_with(key.as_str())
            } else {
                section.key == key
            }
        };
        // The appearance the live slide is in.
        let current = live.and_then(|live| {
            sections
                .iter()
                .position(|s| (s.start..s.start + s.count).contains(&live))
        });
        let after = current.map_or(0, |at| at + 1);
        sections[after..]
            .iter()
            .chain(&sections[..after])
            .find(matches)
            .map(|section| section.start)
    }
}

/// One appearance of a section among the loaded slides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LiveSection {
    /// The section's id in the item, such as `v1`.
    pub id: String,
    /// Its type, such as `verse` or `chorus`.
    pub kind: String,
    /// Its label, or null when it has none (it is then named from its type
    /// and the number in its id, such as "Verse 1").
    pub label: Option<String>,
    /// The key that jumps to it with `live.go_to_section`: a letter for its
    /// type and the number in its id, such as `V1` or `C`.
    pub key: String,
    /// The index of its first slide.
    pub start: usize,
    /// How many slides it has here.
    pub count: usize,
    /// Each of its slides' own row header, when the item gives its slides
    /// one: for a Bible passage, the chapter and verse each slide starts at
    /// (`3:16`). Empty otherwise: the slides go by the section's key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// The running order's pages as pictures (`service.preview_order`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OrderPreview {
    /// Each page, in order: a PNG file in Opal's cache folder. Empty when
    /// the PDF couldn't be drawn.
    pub pages: Vec<Thumbnail>,
}

/// A small picture of a library item (or one of its slides), drawn once
/// and kept in Opal's cache (`library.thumbnail`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Thumbnail {
    /// The picture, a PNG file in Opal's cache folder; none when there is
    /// no picture (see `missing`).
    pub path: Option<String>,
    /// Its width in pixels (0 without one).
    pub width: u32,
    /// Its height in pixels (0 without one).
    pub height: u32,
    /// Why there is no picture, when there isn't one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<ThumbnailMissing>,
}

impl Thumbnail {
    /// No picture, for `reason`.
    #[must_use]
    pub const fn none(reason: ThumbnailMissing) -> Self {
        Self {
            path: None,
            width: 0,
            height: 0,
            missing: Some(reason),
        }
    }
}

/// Why an item has no thumbnail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ThumbnailMissing {
    /// It has nothing to picture: sound, a live feed, a song, or a slide
    /// it doesn't have.
    NoPicture,
    /// Its file is not in the library.
    FileMissing,
    /// Its file could not be read or drawn.
    Unreadable,
}

/// A captured frame from an output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Screenshot {
    /// The output the frame came from.
    pub output: OutputId,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The frame as a PNG file.
    #[serde(with = "base64_bytes")]
    #[schemars(with = "String", extend("contentEncoding" = "base64", "contentMediaType" = "image/png"))]
    pub png: Vec<u8>,
}

/// A connected screen that an output can cover.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Monitor {
    /// The monitor's number, for `output.set_monitor`. Numbers can change
    /// when screens are connected or rearranged, so list them again first.
    pub index: usize,
    /// The system's name for the screen, if it gives one.
    pub name: Option<String>,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// Left edge on the desktop, in physical pixels.
    pub x: i32,
    /// Top edge on the desktop, in physical pixels.
    pub y: i32,
    /// Refresh rate in hertz, if known.
    pub refresh_hz: Option<f64>,
    /// Whether this is the main screen (the one with the menu bar on macOS).
    pub primary: bool,
    /// Where the screen sits in the system's arrangement of screens, in
    /// the units the system arranges them in: points on macOS (where a
    /// Retina screen's pixels are twice its points), pixels elsewhere.
    /// Null when unknown; then `x`, `y`, `width` and `height` stand in.
    #[serde(default)]
    pub arranged: Option<ScreenArea>,
}

/// A rectangle in the system's arrangement of screens.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ScreenArea {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Monitor {
    /// Where the screen sits among the others, for drawing them as the
    /// system arranges them: [`Monitor::arranged`], else its pixels.
    #[must_use]
    pub fn area(&self) -> ScreenArea {
        self.arranged.unwrap_or(ScreenArea {
            x: f64::from(self.x),
            y: f64::from(self.y),
            width: f64::from(self.width),
            height: f64::from(self.height),
        })
    }
}

/// Where an output is in its life.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum OutputState {
    /// Its window is being created.
    Opening,
    /// It is showing frames.
    Open {
        /// Width in physical pixels.
        width: u32,
        /// Height in physical pixels.
        height: u32,
    },
    /// Its monitor is disconnected. It is hidden until the monitor returns.
    MonitorLost,
    /// It could not be opened.
    Failed {
        /// Why, in English.
        problem: String,
    },
    /// It is closed.
    Closed,
}

/// One output and where it is shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OutputInfo {
    /// The output's id, such as `main`.
    pub id: OutputId,
    /// The monitor it covers, or null when it is an ordinary window (for
    /// rehearsing on a computer with one screen).
    pub monitor: Option<usize>,
    /// Where it is in its life.
    pub state: OutputState,
}

/// The answer to `output.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct OutputList {
    /// Every output. The first is the main audience output.
    pub outputs: Vec<OutputInfo>,
    /// Every connected monitor.
    pub monitors: Vec<Monitor>,
    /// The computer's sound outputs, by name, for
    /// `settings.set_sound_output`. Empty when this copy of Opal can't play
    /// sound.
    #[serde(default)]
    pub sound_outputs: Vec<String>,
    /// The computer's cameras and capture devices, by name, for live feeds
    /// (`library.add_live_feed`). Empty when this copy of Opal can't show
    /// them.
    #[serde(default)]
    pub cameras: Vec<String>,
    /// The NDI sources on the network, by name, for live feeds
    /// (`library.add_live_feed`). Empty while NDI is off or can't be used.
    #[serde(default)]
    pub ndi_sources: Vec<String>,
}

/// Everything the registry knows about one command or query, in a form that
/// can be sent over MCP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CommandInfo {
    /// The stable id, such as `live.next_slide`.
    pub id: String,
    /// Command or query.
    pub kind: Kind,
    /// The area, such as `live`.
    pub area: String,
    /// The Fluent key of the title.
    pub title_key: String,
    /// The Fluent key of the description.
    pub description_key: String,
    /// The scope a caller needs.
    pub scope: Scope,
    /// Whether it can be undone.
    pub undoable: bool,
    /// Default keyboard shortcuts.
    pub shortcuts: Vec<String>,
    /// The JSON Schema of its arguments.
    pub args_schema: serde_json::Value,
    /// The JSON Schema of its result.
    pub output_schema: serde_json::Value,
}

/// The answer to `commands.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CommandList {
    /// Every command and query, commands first.
    pub commands: Vec<CommandInfo>,
}

mod base64_bytes {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        STANDARD.decode(text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::{OutputId, Screenshot};

    #[test]
    fn screenshots_carry_png_as_base64() {
        let shot = Screenshot {
            output: OutputId::new("main"),
            width: 1,
            height: 1,
            png: vec![0x89, b'P', b'N', b'G'],
        };
        let json = serde_json::to_value(&shot).unwrap();
        assert_eq!(json["png"], "iVBORw==");
        assert_eq!(serde_json::from_value::<Screenshot>(json).unwrap(), shot);
    }
}

/// The answer to `editor.state`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditorState {
    /// The state revision this snapshot reflects.
    pub revision: u64,
    /// The id of the item open in the editor panel, or null when none is.
    pub id: Option<String>,
    /// The service entry whose own words are being changed, or null when
    /// the editor changes the library's item.
    #[serde(default)]
    pub entry: Option<String>,
}

/// Whether a Bible passage in the service still matches its Bible
/// (`service.passage_status`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PassageStatus {
    /// The library's Bible has other words for these verses (or another
    /// name, short name or copyright line) than the passage keeps.
    pub changed: bool,
    /// The library doesn't have the passage's Bible; it shows from the
    /// words it keeps.
    pub bible_missing: bool,
}

/// What a connected screen is for (`output.set_screen_role`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScreenRole {
    /// Nothing: Opal shows nothing on it.
    #[default]
    None,
    /// The audience: the main output covers it.
    Audience,
    /// The people on stage: a stage display covers it.
    Stage,
}

impl OutputId {
    /// The stage display's id, made by `output.set_screen_role`.
    pub const STAGE: &'static str = "stage";
    /// The audience NDI stream's id, an output with no window.
    pub const NDI_AUDIENCE: &'static str = "ndi-audience";
    /// The stage display NDI stream's id, an output with no window.
    pub const NDI_STAGE: &'static str = "ndi-stage";

    /// The audience NDI stream.
    #[must_use]
    pub fn ndi_audience() -> Self {
        Self::new(Self::NDI_AUDIENCE)
    }

    /// The stage display NDI stream.
    #[must_use]
    pub fn ndi_stage() -> Self {
        Self::new(Self::NDI_STAGE)
    }

    /// Whether this is one of the NDI streams, which have no window.
    #[must_use]
    pub fn is_ndi(&self) -> bool {
        self.0 == Self::NDI_AUDIENCE || self.0 == Self::NDI_STAGE
    }

    /// The stage display made for a screen given the stage role.
    #[must_use]
    pub fn stage() -> Self {
        Self::new(Self::STAGE)
    }
}

/// Where a presentation file has got to in `library.add_presentation`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportStage {
    /// Waiting for the files before it.
    Queued,
    /// Still in cloud storage (iCloud Drive, `OneDrive`, Dropbox): being
    /// downloaded to this computer first.
    Downloading,
    /// Its slides are being made into pictures.
    Converting,
    /// It is in the library (`id`).
    Added,
    /// It could not be imported (`error`); nothing of it was kept.
    Failed,
    /// It was stopped (`library.cancel_import`); nothing of it was kept.
    Cancelled,
}

impl ImportStage {
    /// Whether the import has finished, one way or another.
    #[must_use]
    pub const fn finished(self) -> bool {
        matches!(self, Self::Added | Self::Failed | Self::Cancelled)
    }
}

/// What a `library.import` is doing (`library_import_progress`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportStep {
    /// Reading the file or folder (`total` is how many songs or files it
    /// holds, when known).
    Reading,
    /// Adding what it read to the library (`total` is how many items).
    Adding,
    /// Over, whether it was imported, failed or was stopped: the last
    /// announcement of its job (`done` and `total` are 0).
    Finished,
}

/// One presentation file being imported (`presentation_import_changed`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PresentationImport {
    /// Which import this is, for `library.cancel_import`. Each file of a
    /// `library.add_presentation` has its own.
    pub job: u64,
    /// The file, as given.
    pub path: String,
    /// The file's name, such as `Notices.pptx`.
    pub name: String,
    /// Where it has got to.
    pub stage: ImportStage,
    /// How far it has got: slides made while converting, bytes while
    /// downloading. Null when not known.
    #[serde(default)]
    pub done: Option<u64>,
    /// Of how many slides (converting) or bytes (downloading), or null
    /// when not known.
    #[serde(default)]
    pub total: Option<u64>,
    /// The item added, once it is `added`.
    #[serde(default)]
    pub id: Option<String>,
    /// Why it failed, once it has `failed`.
    #[serde(default)]
    pub error: Option<crate::ApiError>,
}
