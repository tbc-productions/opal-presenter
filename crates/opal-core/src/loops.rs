//! Loops shown in Live and Preview: the timed slides a loop becomes, and the
//! player that moves through them on the core's clock.
//!
//! A loop (`kind: loop`, or a service's own loop) is expanded by the handle
//! into one item whose members are the loop's items, each ready to show
//! ([`LoopFile`] says how long each shows). [`crate::items::ItemSlides`]
//! turns that into slides with a [`LoopPlan`]: each slide's time and the
//! loop item it belongs to. While the loop shows, a [`LoopPlayer`] moves it
//! on, counts rounds and does what the loop says after the last one.
//!
//! The player is driven by the state with explicit instants, so it is tested
//! here without waiting.

use std::time::{Duration, Instant};

use opal_model::loops::RepeatThen;

/// How long one of a loop's items shows, for each of its slides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlotTime {
    /// A number of seconds.
    Seconds(f64),
    /// Until it ends: a video, which plays its length when that is known
    /// (and moves on when it ends, if the outputs say so first).
    UntilEnd(Option<f64>),
    /// Until a countdown reaches a time of day, in seconds after midnight.
    UntilTime(u32),
}

/// How one of a loop's items shows (one per member, in order).
#[derive(Debug, Clone, PartialEq)]
pub struct LoopSlot {
    /// The loop item's id.
    pub id: String,
    /// How long each of its slides shows.
    pub time: SlotTime,
    /// A countdown that ends the loop when it reaches zero.
    pub ends_loop: bool,
}

/// Where a loop showing came from, to follow changes to it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoopSource {
    /// The service entry it is, if it came from the open service.
    pub entry: Option<String>,
    /// The library loop, if it is one.
    pub item: Option<opal_model::ItemId>,
    /// What the loop was when it was expanded, to tell whether it changed
    /// since (the service's copy, or the library's file).
    pub fingerprint: String,
}

/// What the handle works out for a loop besides its members, carried on
/// its [`crate::items::ItemFile`].
#[derive(Debug, Clone, PartialEq)]
pub struct LoopFile {
    /// How each member shows, in order.
    pub slots: Vec<LoopSlot>,
    /// How many rounds it goes; `None` for ever.
    pub rounds: Option<u32>,
    /// What shows after the last round.
    pub then: RepeatThen,
    /// Where it came from.
    pub source: LoopSource,
    /// For `then: next` in Live: the service entry after it, ready to go
    /// live, and its id.
    pub next: Option<(String, Box<crate::items::ItemFile>)>,
}

/// One of a loop's slides: how long it shows and whose it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoopSlide {
    /// How long it shows.
    pub time: SlotTime,
    /// The loop item it belongs to, from 0 (among the items that show).
    pub item: usize,
    /// It ends the loop when its time is up.
    pub ends_loop: bool,
}

impl LoopSlide {
    /// Slide `slot`'s place in the loop, for item number `item`.
    #[must_use]
    pub const fn of(slot: &LoopSlot, item: usize) -> Self {
        Self {
            time: slot.time,
            item,
            ends_loop: slot.ends_loop,
        }
    }

    /// How long it shows, when that doesn't depend on the time of day.
    #[must_use]
    pub fn fixed_seconds(&self) -> Option<f64> {
        if matches!(self.time, SlotTime::UntilTime(_)) {
            return None;
        }
        self.seconds(0.0)
    }

    /// How long it shows, as `live.state` reports it.
    #[must_use]
    pub fn info(&self) -> opal_api::LoopSlideTime {
        opal_api::LoopSlideTime {
            seconds: self.fixed_seconds(),
            until_end: !matches!(self.time, SlotTime::Seconds(_)),
        }
    }

    /// How long it shows if shown at `of_day` (seconds after midnight),
    /// or `None` while that isn't known.
    #[must_use]
    pub fn seconds(&self, of_day: f64) -> Option<f64> {
        match self.time {
            SlotTime::Seconds(seconds) => Some(seconds),
            SlotTime::UntilEnd(length) => length,
            SlotTime::UntilTime(until) => {
                let left = f64::from(until) - of_day;
                // Already past: it shows its finished words briefly.
                Some(if left > 0.0 { left } else { 1.0 })
            }
        }
    }
}

/// A loop's slides as they play: each slide's time, and its rounds.
#[derive(Debug, Clone, PartialEq)]
pub struct LoopPlan {
    /// Each slide, in order.
    pub slides: Vec<LoopSlide>,
    /// How many of the loop's items show.
    pub items: usize,
    /// How many rounds it goes; `None` for ever.
    pub rounds: Option<u32>,
    /// What shows after the last round.
    pub then: RepeatThen,
    /// Where it came from.
    pub source: LoopSource,
}

/// The operator's control of a loop showing (`live.control_loop`,
/// `preview.control_loop`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopControl {
    /// Carry on moving through it.
    Play,
    /// Stop moving on, holding the slide showing.
    Pause,
    /// Start again from the first slide and the first round.
    Restart,
    /// Stop the loop: it stays on the slide showing and no longer moves
    /// on, as if its rounds were done.
    Stop,
    /// Go round again after the last item (`true`), or stop on it
    /// (`false`), for this showing only.
    Repeat(bool),
}

/// The Repeat toggle, for this showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repeat {
    /// As the loop says: its rounds, then what it says.
    Saved,
    /// Round and round, whatever the loop says.
    On,
    /// On to its last item, and stay there.
    Off,
}

/// What happens when a slide's time is up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Show this slide.
    To(usize),
    /// Start the next round from the first slide.
    NewRound,
    /// The loop has finished: show what it says after its rounds.
    End(RepeatThen),
    /// Stay on the slide showing; the loop has finished.
    Stay,
}

/// A loop showing in Live or Preview: where it is in its rounds and time.
#[derive(Debug, Clone)]
pub struct LoopPlayer {
    /// The round, from 1.
    round: u32,
    /// When the slide showing started (moved on in time while paused, so
    /// that time doesn't count).
    shown_at: Instant,
    /// When it was paused, while it is.
    paused_at: Option<Instant>,
    repeat: Repeat,
    finished: bool,
    /// How long the slide showing shows, worked out when it was shown
    /// (a countdown's time depends on the time of day).
    length: Option<f64>,
    /// The loop changed while it played: the new one's deck, to show from
    /// the next round.
    pub(crate) pending: Option<crate::history::Deck>,
    /// For `then: next` in Live: the service entry to show after the last
    /// round, ready to go live.
    pub(crate) next: Option<(String, Box<crate::items::ItemFile>)>,
}

impl LoopPlayer {
    /// A player at the first slide of the first round, shown at `now`;
    /// paused from the start when `paused`.
    #[must_use]
    pub fn new(plan: &LoopPlan, index: usize, now: Instant, paused: bool) -> Self {
        let mut player = Self {
            round: 1,
            shown_at: now,
            paused_at: paused.then_some(now),
            repeat: Repeat::Saved,
            finished: false,
            length: None,
            pending: None,
            next: None,
        };
        player.shown(plan, index, now);
        player
    }

    /// Slide `index` started showing at `now` (moved on by itself, or
    /// chosen by the operator): its time starts again.
    pub fn shown(&mut self, plan: &LoopPlan, index: usize, now: Instant) {
        self.shown_at = now;
        if self.paused_at.is_some() {
            self.paused_at = Some(now);
        }
        self.length = plan
            .slides
            .get(index)
            .and_then(|slide| slide.seconds(of_day()));
    }

    /// When slide `index`'s time is up, or `None` while it doesn't move on
    /// by itself (paused, finished, or a video of unknown length).
    #[must_use]
    pub fn due(&self) -> Option<Instant> {
        if self.paused_at.is_some() || self.finished {
            return None;
        }
        let length = self.length?;
        Some(self.shown_at + Duration::from_secs_f64(length.max(0.0)))
    }

    /// What happens when slide `index`'s time is up (or its video ended).
    /// The round counts on; the state shows the slide.
    pub fn step(&mut self, plan: &LoopPlan, index: usize) -> Step {
        let count = plan.slides.len();
        if plan.slides.get(index).is_some_and(|slide| slide.ends_loop) {
            self.finished = true;
            return Step::End(plan.then.clone());
        }
        if index + 1 < count {
            return Step::To(index + 1);
        }
        let again = match self.repeat {
            Repeat::On => true,
            Repeat::Off => {
                self.finished = true;
                return Step::Stay;
            }
            Repeat::Saved => plan.rounds.is_none_or(|rounds| self.round < rounds),
        };
        if again {
            self.round = self.round.saturating_add(1);
            Step::NewRound
        } else {
            self.finished = true;
            Step::End(plan.then.clone())
        }
    }

    /// Carries out the operator's `control` at `now`. Returns the slide to
    /// show for a restart.
    pub fn control(
        &mut self,
        plan: &LoopPlan,
        index: usize,
        control: LoopControl,
        now: Instant,
    ) -> Option<usize> {
        match control {
            LoopControl::Play => {
                if let Some(paused) = self.paused_at.take() {
                    // The time paused doesn't count.
                    self.shown_at += now.saturating_duration_since(paused);
                }
                if self.finished {
                    // Played again after it finished: from the slide
                    // showing, with its full time.
                    self.finished = false;
                    self.shown(plan, index, now);
                }
                None
            }
            LoopControl::Pause => {
                if self.paused_at.is_none() {
                    self.paused_at = Some(now);
                }
                None
            }
            LoopControl::Restart => {
                self.round = 1;
                self.finished = false;
                self.shown(plan, 0, now);
                Some(0)
            }
            LoopControl::Stop => {
                self.finished = true;
                None
            }
            LoopControl::Repeat(on) => {
                self.repeat = if on { Repeat::On } else { Repeat::Off };
                // Stopped on the last item with Repeat off: on again, it
                // goes back to the start after the last item's time.
                if on && self.finished {
                    self.finished = false;
                    self.shown(plan, index, now);
                }
                None
            }
        }
    }

    /// A new round started (with the loop as it is now, `plan`).
    pub fn restarted_round(&mut self, plan: &LoopPlan, now: Instant) {
        self.shown(plan, 0, now);
    }

    /// Whether it has finished.
    #[must_use]
    pub const fn finished(&self) -> bool {
        self.finished
    }

    /// Where it is, at slide `index`, for `loop_changed`.
    #[must_use]
    pub fn status(&self, plan: &LoopPlan, index: usize, now: Instant) -> opal_api::LoopStatus {
        let at = self.paused_at.unwrap_or(now);
        let elapsed = at.saturating_duration_since(self.shown_at).as_secs_f64();
        let remaining = self.length.map(|length| (length - elapsed).max(0.0));
        let of_day = of_day();
        let rest: Option<f64> = plan
            .slides
            .iter()
            .skip(index + 1)
            .map(|slide| slide.seconds(of_day))
            .sum();
        let repeat = match self.repeat {
            Repeat::On => true,
            Repeat::Off => false,
            Repeat::Saved => plan.rounds != Some(1),
        };
        opal_api::LoopStatus {
            slide: index,
            item: plan.slides.get(index).map_or(0, |slide| slide.item),
            items: plan.items,
            round: self.round,
            rounds: plan.rounds,
            elapsed,
            remaining,
            round_remaining: remaining.zip(rest).map(|(a, b)| a + b),
            paused: self.paused_at.is_some(),
            repeat,
            finished: self.finished,
        }
    }
}

/// Why a change to a loop (`loop.*`) couldn't be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopEditError {
    /// The loop has no item with this id.
    NoItem(String),
    /// The change doesn't make sense for the loop or its items: what is
    /// wrong.
    Invalid(String),
}

impl std::fmt::Display for LoopEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoItem(id) => write!(f, "the loop has no item `{id}`"),
            Self::Invalid(problem) => f.write_str(problem),
        }
    }
}

/// The shortest and longest time an item of a loop shows, in seconds.
pub const LOOP_SECONDS: std::ops::RangeInclusive<f64> = 0.5..=3600.0;

/// Makes the change the editor was asked for (one of the `loop.*`
/// requests) to `content`, the loop open in it. `kind_of` says what each
/// library item is, where that is known; a change that needs a kind (Until
/// it ends, pages, sound, ending the loop) is refused for an item of
/// another kind, and allowed while the kind isn't known. Other requests
/// are refused.
///
/// The editor calls this for its unsaved copy; the core calls it first on
/// the loop as saved, to refuse what can't be done.
///
/// # Errors
///
/// [`LoopEditError`] when an item isn't in the loop or the change doesn't
/// suit it. Nothing changes then.
#[allow(clippy::too_many_lines, reason = "one arm for each change")]
pub fn edit_loop(
    content: &mut opal_model::loops::LoopContent,
    request: &opal_api::EditorRequest,
    kind_of: &dyn Fn(&opal_model::ItemId) -> Option<opal_model::loops::LoopKind>,
) -> Result<(), LoopEditError> {
    use opal_api::{EditorRequest, LoopTime};
    use opal_model::loops::{LoopItem, LoopKind};
    let invalid = |problem: &str| Err(LoopEditError::Invalid(problem.to_owned()));
    // The places of `ids` in the loop, in the loop's order.
    let places = |content: &opal_model::loops::LoopContent,
                  ids: &[String]|
     -> Result<Vec<usize>, LoopEditError> {
        let mut places = Vec::new();
        for id in ids {
            let at = content
                .items
                .iter()
                .position(|item| item.id == *id)
                .ok_or_else(|| LoopEditError::NoItem(id.clone()))?;
            if !places.contains(&at) {
                places.push(at);
            }
        }
        places.sort_unstable();
        Ok(places)
    };
    let kind = |item: &LoopItem| kind_of(&item.item);
    let chosen = |content: &opal_model::loops::LoopContent,
                  ids: &[String],
                  all: bool|
     -> Result<Vec<usize>, LoopEditError> {
        if all {
            if !ids.is_empty() {
                return Err(LoopEditError::Invalid(
                    "give either items or `all`, not both".into(),
                ));
            }
            return Ok(Vec::new());
        }
        if ids.is_empty() {
            return Err(LoopEditError::Invalid(
                "give the loop's items, by id, or `all`".into(),
            ));
        }
        places(content, ids)
    };
    match request {
        EditorRequest::LoopAddItems { items, at } => {
            if items.is_empty() {
                return invalid("give the library items to add");
            }
            let mut added = Vec::new();
            let mut taken = content.clone();
            for choice in items {
                let item: opal_model::ItemId = choice.item.parse().map_err(|_| {
                    LoopEditError::Invalid(format!("`{}` is not an item id", choice.item))
                })?;
                let id = taken.new_item_id();
                let new = LoopItem {
                    id,
                    item,
                    title: choice.title.clone(),
                    seconds: None,
                    transition: None,
                    pages: None,
                    sound: None,
                    ends_loop: false,
                    snapshot: None,
                    own_copy: false,
                    extra: opal_model::Extra::new(),
                };
                taken.items.push(new.clone());
                added.push(new);
            }
            let at = at.unwrap_or(content.items.len()).min(content.items.len());
            content.items.splice(at..at, added);
        }
        EditorRequest::LoopRemoveItems { items } => {
            if items.is_empty() {
                return invalid("give the loop's items to remove, by id");
            }
            let places = places(content, items)?;
            for at in places.into_iter().rev() {
                content.items.remove(at);
            }
        }
        EditorRequest::LoopMoveItems { items, to } => {
            if items.is_empty() {
                return invalid("give the loop's items to move, by id");
            }
            let places = places(content, items)?;
            let mut moved = Vec::new();
            for at in places.into_iter().rev() {
                moved.insert(0, content.items.remove(at));
            }
            let to = (*to).min(content.items.len());
            content.items.splice(to..to, moved);
        }
        EditorRequest::LoopSetTiming { items, all, time } => {
            let places = chosen(content, items, *all)?;
            if let LoopTime::Seconds(seconds) = time
                && !LOOP_SECONDS.contains(seconds)
            {
                return invalid("an item shows for 0.5 to 3600 sec");
            }
            if *all {
                content.defaults.seconds = match time {
                    LoopTime::Seconds(seconds) => Some(*seconds),
                    LoopTime::Default => None,
                    LoopTime::UntilEnd => {
                        return invalid(
                            "the loop's Default is a number of seconds; only videos and                              countdowns can show until they end",
                        );
                    }
                };
                for item in &mut content.items {
                    item.seconds = None;
                }
                return Ok(());
            }
            if *time == LoopTime::UntilEnd
                && let Some(item) = places
                    .iter()
                    .map(|at| &content.items[*at])
                    .find(|item| kind(item).is_some_and(|kind| !kind.ends_by_itself()))
            {
                return Err(LoopEditError::Invalid(format!(
                    "only videos and countdowns show until they end; `{}` isn't one",
                    item.id
                )));
            }
            for at in places {
                content.items[at].seconds = match time {
                    LoopTime::Seconds(seconds) => Some(*seconds),
                    LoopTime::Default | LoopTime::UntilEnd => None,
                };
            }
        }
        EditorRequest::LoopSetTransition {
            items,
            all,
            transition,
        } => {
            let places = chosen(content, items, *all)?;
            let transition = match transition {
                Some(transition) => {
                    Some(crate::state::model_transition(transition).ok_or_else(|| {
                        LoopEditError::Invalid(format!("`{}` is not a transition", transition.kind))
                    })?)
                }
                None => None,
            };
            if *all {
                content.defaults.transition = transition;
                for item in &mut content.items {
                    item.transition = None;
                }
                return Ok(());
            }
            for at in places {
                content.items[at].transition.clone_from(&transition);
            }
        }
        EditorRequest::LoopResetItems { items } => {
            if items.is_empty() {
                return invalid("give the loop's items to reset, by id");
            }
            for at in places(content, items)? {
                content.items[at].seconds = None;
                content.items[at].transition = None;
            }
        }
        EditorRequest::LoopSetRepeat { times, then } => {
            if times.is_some_and(|times| !(1..=999).contains(&times)) {
                return invalid("a loop goes round 1 to 999 times, or for ever");
            }
            content.repeat.times = *times;
            // What comes after only matters when it stops.
            content.repeat.then = times.map(|_| opal_model::loops::RepeatThen::from(then.name()));
        }
        EditorRequest::LoopSetItem {
            item,
            pages,
            sound,
            ends_loop,
        } => {
            let at = places(content, std::slice::from_ref(item))?[0];
            let known = kind(&content.items[at]);
            let wrong = |wanted: LoopKind, what: &str| {
                known
                    .is_some_and(|kind| kind != wanted)
                    .then(|| LoopEditError::Invalid(format!("only {what}; `{item}` isn't one")))
            };
            if pages.is_some()
                && let Some(error) = wrong(LoopKind::Presentation, "presentations have pages")
            {
                return Err(error);
            }
            if sound.is_some()
                && let Some(error) = wrong(LoopKind::Video, "videos have sound")
            {
                return Err(error);
            }
            if ends_loop.is_some()
                && let Some(error) = wrong(LoopKind::Countdown, "countdowns can end the loop")
            {
                return Err(error);
            }
            let pages = pages.as_ref().map(|pages| pages.trim().to_owned());
            if let Some(spec) = pages.as_deref().filter(|spec| !spec.is_empty())
                && !pages_read(spec)
            {
                return Err(LoopEditError::Invalid(format!(
                    "`{spec}` isn't pages, such as 1-3,5"
                )));
            }
            let found = &mut content.items[at];
            if let Some(pages) = pages {
                found.pages = Some(pages).filter(|pages| !pages.is_empty());
            }
            if let Some(sound) = sound {
                // On when absent.
                found.sound = (!sound).then_some(false);
            }
            if let Some(ends_loop) = ends_loop {
                found.ends_loop = *ends_loop;
            }
        }
        _ => return invalid("that isn't a change to a loop"),
    }
    Ok(())
}

/// Whether `spec` reads as pages: numbers from 1 and ranges, by commas.
fn pages_read(spec: &str) -> bool {
    spec.split(',').all(|part| {
        let part = part.trim();
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        matches!(
            (from.trim().parse::<usize>(), to.trim().parse::<usize>()),
            (Ok(from), Ok(to)) if from >= 1 && to >= from
        )
    })
}

/// Whether `request` is a change to a loop (`loop.*`).
#[must_use]
pub const fn is_loop_edit(request: &opal_api::EditorRequest) -> bool {
    use opal_api::EditorRequest;
    matches!(
        request,
        EditorRequest::LoopAddItems { .. }
            | EditorRequest::LoopRemoveItems { .. }
            | EditorRequest::LoopMoveItems { .. }
            | EditorRequest::LoopSetTiming { .. }
            | EditorRequest::LoopSetTransition { .. }
            | EditorRequest::LoopResetItems { .. }
            | EditorRequest::LoopSetRepeat { .. }
            | EditorRequest::LoopSetItem { .. }
    )
}

/// The time of day now, in seconds after midnight, for countdowns to a
/// time of day.
fn of_day() -> f64 {
    let now = jiff::ZonedDateTime::now();
    f64::from(now.hour()) * 3600.0
        + f64::from(now.minute()) * 60.0
        + f64::from(now.second())
        + f64::from(now.subsec_nanosecond()) / 1e9
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(times: &[f64], rounds: Option<u32>, then: RepeatThen) -> LoopPlan {
        LoopPlan {
            slides: times
                .iter()
                .enumerate()
                .map(|(item, seconds)| LoopSlide {
                    time: SlotTime::Seconds(*seconds),
                    item,
                    ends_loop: false,
                })
                .collect(),
            items: times.len(),
            rounds,
            then,
            source: LoopSource::default(),
        }
    }

    #[test]
    fn live_state_reports_each_slides_time() {
        let slide = |time| LoopSlide {
            time,
            item: 0,
            ends_loop: false,
        };
        let info = |time| {
            let info = slide(time).info();
            (info.seconds, info.until_end)
        };
        assert_eq!(info(SlotTime::Seconds(8.0)), (Some(8.0), false));
        assert_eq!(info(SlotTime::UntilEnd(Some(30.0))), (Some(30.0), true));
        assert_eq!(info(SlotTime::UntilEnd(None)), (None, true));
        // A countdown's time depends on the time of day.
        assert_eq!(info(SlotTime::UntilTime(36_000)), (None, true));
    }

    #[test]
    fn each_slide_shows_for_its_own_time() {
        let plan = plan(&[5.0, 12.0], None, RepeatThen::Last);
        let start = Instant::now();
        let mut player = LoopPlayer::new(&plan, 0, start, false);
        assert_eq!(player.due(), Some(start + Duration::from_secs(5)));
        assert_eq!(player.step(&plan, 0), Step::To(1));
        let later = start + Duration::from_secs(5);
        player.shown(&plan, 1, later);
        assert_eq!(player.due(), Some(later + Duration::from_secs(12)));
        let status = player.status(&plan, 1, later + Duration::from_secs(2));
        assert_eq!((status.item, status.items, status.round), (1, 2, 1));
        assert!((status.elapsed - 2.0).abs() < 1e-9);
        assert_eq!(status.remaining, Some(10.0));
        assert_eq!(status.round_remaining, Some(10.0));
    }

    #[test]
    fn rounds_then_what_the_loop_says() {
        let plan = plan(&[1.0, 1.0], Some(2), RepeatThen::Black);
        let now = Instant::now();
        let mut player = LoopPlayer::new(&plan, 0, now, false);
        assert_eq!(player.step(&plan, 0), Step::To(1));
        assert_eq!(player.step(&plan, 1), Step::NewRound);
        assert_eq!(player.status(&plan, 0, now).round, 2);
        assert_eq!(player.step(&plan, 1), Step::End(RepeatThen::Black));
        assert!(player.finished() && player.due().is_none());

        // For ever: round and round.
        let plan = self::plan(&[1.0], None, RepeatThen::Next);
        let mut player = LoopPlayer::new(&plan, 0, now, false);
        for round in 2..10 {
            assert_eq!(player.step(&plan, 0), Step::NewRound);
            assert_eq!(player.status(&plan, 0, now).round, round);
        }
    }

    #[test]
    fn a_countdown_can_end_the_loop() {
        let mut plan = plan(&[1.0, 3.0, 1.0], None, RepeatThen::Theme);
        plan.slides[1].ends_loop = true;
        let mut player = LoopPlayer::new(&plan, 0, Instant::now(), false);
        assert_eq!(player.step(&plan, 0), Step::To(1));
        assert_eq!(player.step(&plan, 1), Step::End(RepeatThen::Theme));
    }

    #[test]
    fn pausing_holds_the_time() {
        let plan = plan(&[10.0], None, RepeatThen::Last);
        let start = Instant::now();
        let mut player = LoopPlayer::new(&plan, 0, start, false);
        player.control(&plan, 0, LoopControl::Pause, start + Duration::from_secs(4));
        assert_eq!(player.due(), None);
        let status = player.status(&plan, 0, start + Duration::from_secs(60));
        assert!(status.paused);
        assert!((status.elapsed - 4.0).abs() < 1e-9);
        // Played again 56 seconds later: 6 seconds are left.
        let resumed = start + Duration::from_secs(60);
        player.control(&plan, 0, LoopControl::Play, resumed);
        assert_eq!(player.due(), Some(resumed + Duration::from_secs(6)));
        // Starting again goes back to the first round's first slide.
        player.step(&plan, 0);
        assert_eq!(
            player.control(&plan, 0, LoopControl::Restart, resumed),
            Some(0)
        );
        assert_eq!(player.status(&plan, 0, resumed).round, 1);
    }

    #[test]
    fn repeat_off_stays_on_the_last_item_and_on_goes_round_again() {
        let plan = plan(&[1.0, 1.0], Some(5), RepeatThen::Black);
        let now = Instant::now();
        let mut player = LoopPlayer::new(&plan, 0, now, false);
        assert!(player.status(&plan, 0, now).repeat);
        player.control(&plan, 0, LoopControl::Repeat(false), now);
        assert!(!player.status(&plan, 0, now).repeat);
        assert_eq!(player.step(&plan, 0), Step::To(1));
        assert_eq!(player.step(&plan, 1), Step::Stay);
        assert!(player.finished() && player.due().is_none());
        // On again: the last item gets its time, then the start, round
        // after round, past the loop's own five.
        player.control(&plan, 1, LoopControl::Repeat(true), now);
        assert!(!player.finished());
        assert_eq!(player.due(), Some(now + Duration::from_secs(1)));
        for _ in 0..10 {
            assert_eq!(player.step(&plan, 1), Step::NewRound);
        }
        // A loop that goes once doesn't repeat until told to.
        let once = self::plan(&[1.0], Some(1), RepeatThen::Last);
        let player = LoopPlayer::new(&once, 0, now, false);
        assert!(!player.status(&once, 0, now).repeat);
    }

    mod editing {
        use opal_api::{EditorRequest, EntryTransition, LoopEnd, LoopItemChoice, LoopTime};
        use opal_model::ItemId;
        use opal_model::loops::{LoopContent, LoopKind, RepeatThen};

        use super::super::{LoopEditError, edit_loop};

        /// A loop of a picture, a video and a presentation (`i1` to `i3`).
        fn three() -> (LoopContent, [ItemId; 3]) {
            let ids = [ItemId::generate(), ItemId::generate(), ItemId::generate()];
            let mut content = LoopContent::default();
            let request = EditorRequest::LoopAddItems {
                items: ids
                    .iter()
                    .zip(["Picture", "Video", "Slides.pdf"])
                    .map(|(id, title)| LoopItemChoice {
                        item: id.to_string(),
                        title: title.into(),
                        kind: String::new(),
                    })
                    .collect(),
                at: None,
            };
            edit_loop(&mut content, &request, &|_| None).unwrap();
            (content, ids)
        }

        fn ids(content: &LoopContent) -> Vec<&str> {
            content.items.iter().map(|item| item.id.as_str()).collect()
        }

        #[test]
        fn items_are_added_removed_and_moved() {
            let (mut content, _) = three();
            assert_eq!(ids(&content), ["i1", "i2", "i3"]);
            assert_eq!(content.items[2].title, "Slides.pdf");
            let none = |_: &ItemId| None;
            let request = EditorRequest::LoopMoveItems {
                items: vec!["i3".into(), "i1".into()],
                to: 0,
            };
            edit_loop(&mut content, &request, &none).unwrap();
            assert_eq!(ids(&content), ["i1", "i3", "i2"]);
            let request = EditorRequest::LoopRemoveItems {
                items: vec!["i3".into()],
            };
            edit_loop(&mut content, &request, &none).unwrap();
            assert_eq!(ids(&content), ["i1", "i2"]);
            let request = EditorRequest::LoopRemoveItems {
                items: vec!["i9".into()],
            };
            assert_eq!(
                edit_loop(&mut content, &request, &none),
                Err(LoopEditError::NoItem("i9".into()))
            );
            // New items take ids not in use, at the place given.
            let request = EditorRequest::LoopAddItems {
                items: vec![LoopItemChoice {
                    item: ItemId::generate().to_string(),
                    title: "Again".into(),
                    kind: String::new(),
                }],
                at: Some(1),
            };
            edit_loop(&mut content, &request, &none).unwrap();
            assert_eq!(ids(&content), ["i1", "i3", "i2"]);
        }

        #[test]
        fn times_suit_each_kind_and_all_sets_the_default() {
            let (mut content, ids) = three();
            let kinds = [LoopKind::Picture, LoopKind::Video, LoopKind::Presentation];
            let kind_of = |id: &ItemId| ids.iter().position(|i| i == id).map(|at| kinds[at]);
            let timing = |items: &[&str], all, time| EditorRequest::LoopSetTiming {
                items: items.iter().map(|id| (*id).to_owned()).collect(),
                all,
                time,
            };
            edit_loop(
                &mut content,
                &timing(&["i1", "i2"], false, LoopTime::Seconds(12.0)),
                &kind_of,
            )
            .unwrap();
            assert_eq!(content.items[1].seconds, Some(12.0));
            // Until it ends: only the video.
            edit_loop(
                &mut content,
                &timing(&["i2"], false, LoopTime::UntilEnd),
                &kind_of,
            )
            .unwrap();
            assert_eq!(content.items[1].seconds, None);
            let wrong = edit_loop(
                &mut content,
                &timing(&["i1"], false, LoopTime::UntilEnd),
                &kind_of,
            );
            assert!(matches!(wrong, Err(LoopEditError::Invalid(_))));
            assert_eq!(content.items[0].seconds, Some(12.0), "nothing changed");
            // All: the Default, and no item keeps a time of its own.
            edit_loop(
                &mut content,
                &timing(&[], true, LoopTime::Seconds(6.0)),
                &kind_of,
            )
            .unwrap();
            assert_eq!(content.defaults.seconds, Some(6.0));
            assert!(content.items.iter().all(|item| item.seconds.is_none()));
            edit_loop(
                &mut content,
                &timing(&[], true, LoopTime::Default),
                &kind_of,
            )
            .unwrap();
            assert_eq!(content.defaults.seconds, None);
            assert!(
                edit_loop(
                    &mut content,
                    &timing(&[], true, LoopTime::UntilEnd),
                    &kind_of
                )
                .is_err()
            );
            assert!(
                edit_loop(
                    &mut content,
                    &timing(&["i1"], false, LoopTime::Seconds(0.0)),
                    &kind_of
                )
                .is_err()
            );
        }

        #[test]
        fn transitions_reset_repeat_and_item_details() {
            let (mut content, ids) = three();
            let kinds = [LoopKind::Picture, LoopKind::Video, LoopKind::Presentation];
            let kind_of = |id: &ItemId| ids.iter().position(|i| i == id).map(|at| kinds[at]);
            let fade = EntryTransition {
                kind: "fade".into(),
                seconds: Some(1.0),
                direction: None,
            };
            let request = EditorRequest::LoopSetTransition {
                items: vec!["i1".into()],
                all: false,
                transition: Some(fade.clone()),
            };
            edit_loop(&mut content, &request, &kind_of).unwrap();
            assert!(content.items[0].transition.is_some());
            content.items[0].seconds = Some(3.0);
            let request = EditorRequest::LoopResetItems {
                items: vec!["i1".into()],
            };
            edit_loop(&mut content, &request, &kind_of).unwrap();
            assert_eq!(
                (content.items[0].seconds, &content.items[0].transition),
                (None, &None)
            );
            let request = EditorRequest::LoopSetTransition {
                items: Vec::new(),
                all: true,
                transition: Some(fade),
            };
            edit_loop(&mut content, &request, &kind_of).unwrap();
            assert!(content.defaults.transition.is_some());

            let request = EditorRequest::LoopSetRepeat {
                times: Some(3),
                then: LoopEnd::Next,
            };
            edit_loop(&mut content, &request, &kind_of).unwrap();
            assert_eq!(content.repeat.rounds(), Some(3));
            assert_eq!(content.repeat.then(), RepeatThen::Next);
            let request = EditorRequest::LoopSetRepeat {
                times: None,
                then: LoopEnd::Black,
            };
            edit_loop(&mut content, &request, &kind_of).unwrap();
            assert!(content.repeat.is_empty(), "for ever");

            let set =
                |item: &str, pages: Option<&str>, sound, ends_loop| EditorRequest::LoopSetItem {
                    item: item.into(),
                    pages: pages.map(str::to_owned),
                    sound,
                    ends_loop,
                };
            edit_loop(
                &mut content,
                &set("i3", Some("1-3,5"), None, None),
                &kind_of,
            )
            .unwrap();
            assert_eq!(content.items[2].pages.as_deref(), Some("1-3,5"));
            edit_loop(&mut content, &set("i3", Some(""), None, None), &kind_of).unwrap();
            assert_eq!(content.items[2].pages, None);
            assert!(
                edit_loop(
                    &mut content,
                    &set("i3", Some("three"), None, None),
                    &kind_of
                )
                .is_err()
            );
            assert!(edit_loop(&mut content, &set("i1", Some("1"), None, None), &kind_of).is_err());
            edit_loop(&mut content, &set("i2", None, Some(false), None), &kind_of).unwrap();
            assert_eq!(content.items[1].sound, Some(false));
            edit_loop(&mut content, &set("i2", None, Some(true), None), &kind_of).unwrap();
            assert_eq!(content.items[1].sound, None);
            assert!(edit_loop(&mut content, &set("i2", None, None, Some(true)), &kind_of).is_err());
            // Anything else isn't a change to a loop.
            assert!(edit_loop(&mut content, &EditorRequest::InsertCopyright, &kind_of).is_err());
        }
    }

    #[test]
    fn a_video_of_unknown_length_waits_for_its_end() {
        let mut plan = plan(&[1.0], None, RepeatThen::Last);
        plan.slides[0].time = SlotTime::UntilEnd(None);
        let player = LoopPlayer::new(&plan, 0, Instant::now(), false);
        assert_eq!(player.due(), None);
        assert_eq!(player.status(&plan, 0, Instant::now()).remaining, None);
    }
}
