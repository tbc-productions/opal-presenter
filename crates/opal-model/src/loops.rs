//! Loops (`kind: loop`): library items shown one after another, each for its
//! own time, going round again.
//!
//! A loop holds library items by id (custom slides, pictures, videos,
//! presentations and PDFs, countdowns and web pages), with a default time
//! and transition for every item that has none of its own, and how many
//! rounds it goes before something else shows. A loop is kept in the
//! library (`loops/`) or belongs to one service only, as a service entry
//! of `"type": "loop"`.
//!
//! The format is specified in `docs/format/library-item.md` (Loops), and

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Extra;
use crate::ids::ItemId;
use crate::item::{Body, Item};
use crate::names::named_enum;
use crate::theme::Transition;

/// How long an item shows when neither it nor the loop's Default says.
pub const DEFAULT_SECONDS: f64 = 8.0;

/// A loop's `content`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LoopContent {
    /// The loop's Default, for every item without its own.
    #[serde(default, skip_serializing_if = "LoopDefaults::is_empty")]
    pub defaults: LoopDefaults,
    /// How many rounds, and what shows after the last.
    #[serde(default, skip_serializing_if = "LoopRepeat::is_empty")]
    pub repeat: LoopRepeat,
    /// The items, in the order they show.
    #[serde(default)]
    pub items: Vec<LoopItem>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// A loop's Default: the time and transition of items without their own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LoopDefaults {
    /// How long an item shows, in seconds; [`DEFAULT_SECONDS`] when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// The transition into each item; each slide's usual one when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl LoopDefaults {
    /// Whether nothing is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.seconds.is_none() && self.transition.is_none() && self.extra.is_empty()
    }
}

/// How many rounds a loop goes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LoopRepeat {
    /// The number of rounds, 1 or more; for ever when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<u32>,
    /// What shows after the last round; ignored when it goes for ever.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<RepeatThen>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl LoopRepeat {
    /// Whether nothing is set: the loop goes for ever.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.times.is_none() && self.then.is_none() && self.extra.is_empty()
    }

    /// The number of rounds, or `None` for ever. A count of 0 is read as
    /// one round.
    #[must_use]
    pub fn rounds(&self) -> Option<u32> {
        self.times.map(|times| times.max(1))
    }

    /// What shows after the last round: `last` unless it says otherwise
    /// (a value Opal doesn't know shows as `last`).
    #[must_use]
    pub fn then(&self) -> RepeatThen {
        match &self.then {
            Some(then) if then.is_known() => then.clone(),
            _ => RepeatThen::Last,
        }
    }
}

named_enum! {
    /// What shows after a loop's last round.
    pub enum RepeatThen {
        /// Stay on the last item.
        Last = "last",
        /// A black screen.
        Black = "black",
        /// The theme's background, with no words.
        Theme = "theme",
        /// The next service item (or the last item when there isn't one).
        Next = "next",
    }
}

/// One item of a loop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopItem {
    /// Unique within the loop: letters, digits, `-` and `_`.
    pub id: String,
    /// The library item.
    pub item: ItemId,
    /// The item's title when it was added, shown when it has gone missing.
    #[serde(default)]
    pub title: String,
    /// How long it shows, in seconds: for a presentation, each page; for a
    /// video or countdown, instead of until it ends. The Default when
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// The transition into it, instead of the Default's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// A presentation's pages to show (`1-3,5`); every page when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pages: Option<String>,
    /// A video's sound; on when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<bool>,
    /// A countdown ends the loop when it reaches zero.
    #[serde(
        rename = "endsLoop",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub ends_loop: bool,
    /// Custom slides changed for one service only: their own copy. Only in
    /// a service's copy of a loop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Value>,
    /// `snapshot` is shown instead of the library's slides.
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

impl LoopItem {
    /// An item for `item`, with its title, using the Default for the rest.
    #[must_use]
    pub fn of(id: impl Into<String>, item: &Item) -> Self {
        Self {
            id: id.into(),
            item: item.id,
            title: item.title.clone(),
            seconds: None,
            transition: None,
            pages: None,
            sound: None,
            ends_loop: false,
            snapshot: None,
            own_copy: false,
            extra: Extra::new(),
        }
    }

    /// The slides' own copy for this service, as an item, when it shows
    /// one.
    #[must_use]
    pub fn own_item(&self) -> Option<Item> {
        if !self.own_copy {
            return None;
        }
        let bytes = serde_json::to_vec(self.snapshot.as_ref()?).ok()?;
        Item::from_slice(&bytes).ok().map(|loaded| loaded.item)
    }
}

impl LoopContent {
    /// The item with `id`.
    #[must_use]
    pub fn item(&self, id: &str) -> Option<&LoopItem> {
        self.items.iter().find(|item| item.id == id)
    }

    /// An item id not yet used: `i1`, `i2`…
    #[must_use]
    pub fn new_item_id(&self) -> String {
        (1..=self.items.len() + 1)
            .map(|n| format!("i{n}"))
            .find(|id| self.item(id).is_none())
            .unwrap_or_default()
    }

    /// The Default's time, in seconds.
    #[must_use]
    pub fn default_seconds(&self) -> f64 {
        self.defaults
            .seconds
            .filter(|s| s.is_finite() && *s > 0.0)
            .unwrap_or(DEFAULT_SECONDS)
    }

    /// The time `item` sets for itself, else the Default's. `None` is
    /// left to the kind: a video or countdown without its own time runs
    /// until it ends.
    #[must_use]
    pub fn own_seconds(item: &LoopItem) -> Option<f64> {
        item.seconds.filter(|s| s.is_finite() && *s > 0.0)
    }

    /// The transition into `item`: its own, else the Default's, else
    /// `None` for each slide's usual one.
    #[must_use]
    pub fn transition_of<'a>(&'a self, item: &'a LoopItem) -> Option<&'a Transition> {
        item.transition
            .as_ref()
            .or(self.defaults.transition.as_ref())
    }
}

/// Whether an item can be in a loop: custom slides, a picture or video, a
/// presentation or PDF, a countdown or a web page. Songs, Bible passages,
/// sound, live feeds and other loops can't.
#[must_use]
pub fn can_be_in_loop(item: &Item) -> bool {
    LoopKind::of(item).is_some()
}

/// What a loop's item is, for what can be set on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoopKind {
    /// Custom slides.
    Slides,
    /// A picture.
    Picture,
    /// A video.
    Video,
    /// A presentation or PDF: its pages.
    Presentation,
    /// A countdown or clock.
    Countdown,
    /// A web page.
    Web,
}

impl LoopKind {
    /// What `item` is in a loop, or `None` when it can't be in one.
    #[must_use]
    pub fn of(item: &Item) -> Option<Self> {
        match &item.body {
            Body::Media { content, .. } if content.is_image() => Some(Self::Picture),
            Body::Media { content, .. } if content.media_type == crate::media::MediaType::Video => {
                Some(Self::Video)
            }
            Body::Presentation { .. } => Some(Self::Presentation),
            Body::Slides { .. } => Some(Self::Slides),
            Body::Countdown { .. } => Some(Self::Countdown),
            Body::Web { .. } => Some(Self::Web),
            _ => None,
        }
    }

    /// Whether it shows until it ends by itself when it has no time of its
    /// own: a video or a countdown.
    #[must_use]
    pub const fn ends_by_itself(self) -> bool {
        matches!(self, Self::Video | Self::Countdown)
    }

    /// Its name in `service.state` (`picture`, `video`, …).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Slides => "slides",
            Self::Picture => "picture",
            Self::Video => "video",
            Self::Presentation => "presentation",
            Self::Countdown => "countdown",
            Self::Web => "web",
        }
    }
}

/// The pages `spec` chooses (`1-3,5`, numbered from 1) of a presentation
/// with `count` pages, as indexes from 0 in the order written. Pages past
/// the end are left out; without a spec (or one that doesn't read), every
/// page.
#[must_use]
pub fn chosen_pages(spec: Option<&str>, count: usize) -> Vec<usize> {
    let every = || (0..count).collect();
    let Some(spec) = spec.map(str::trim).filter(|s| !s.is_empty()) else {
        return every();
    };
    let mut pages = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        let (from, to) = match part.split_once('-') {
            Some((from, to)) => (from.trim().parse::<usize>(), to.trim().parse::<usize>()),
            None => (part.parse::<usize>(), part.parse::<usize>()),
        };
        let (Ok(from), Ok(to)) = (from, to) else {
            return every();
        };
        if from == 0 || to < from {
            return every();
        }
        pages.extend((from..=to.min(count)).map(|page| page - 1));
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_read_as_numbers_and_ranges() {
        assert_eq!(chosen_pages(None, 3), [0, 1, 2]);
        assert_eq!(chosen_pages(Some("1-3,5"), 10), [0, 1, 2, 4]);
        assert_eq!(chosen_pages(Some(" 2 , 4-5 "), 4), [1, 3]);
        assert_eq!(chosen_pages(Some("7"), 4), Vec::<usize>::new());
        assert_eq!(chosen_pages(Some("nonsense"), 2), [0, 1]);
        assert_eq!(chosen_pages(Some("3-1"), 4), [0, 1, 2, 3]);
    }

    #[test]
    fn rounds_and_then() {
        let mut repeat = LoopRepeat::default();
        assert_eq!(repeat.rounds(), None);
        assert_eq!(repeat.then(), RepeatThen::Last);
        repeat.times = Some(0);
        repeat.then = Some(RepeatThen::from("sideways"));
        assert_eq!(repeat.rounds(), Some(1));
        assert_eq!(repeat.then(), RepeatThen::Last);
        repeat.then = Some(RepeatThen::Next);
        assert_eq!(repeat.then(), RepeatThen::Next);
    }

    #[test]
    fn item_ids_fill_gaps() {
        let id = ItemId::generate();
        let mut content = LoopContent::default();
        assert_eq!(content.new_item_id(), "i1");
        let mut item = LoopItem::of(
            "i2",
            &Item::new(
                id,
                "A",
                Body::Opaque {
                    kind: crate::Kind::Unknown("x".into()),
                    core: Extra::new(),
                    content: Extra::new(),
                },
            ),
        );
        content.items.push(item.clone());
        assert_eq!(content.new_item_id(), "i1");
        item.id = "i1".into();
        content.items.push(item);
        assert_eq!(content.new_item_id(), "i3");
        assert!((content.default_seconds() - DEFAULT_SECONDS).abs() < f64::EPSILON);
    }
}
