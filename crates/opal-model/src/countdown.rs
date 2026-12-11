//! Countdowns and clocks (`kind: countdown`).
//!
//! A countdown counts down to a time of day (`until`, such as the start of
//! the service) or for a length of time from when it is shown (`seconds`).
//! With neither, it is a clock showing the time of day. An optional heading
//! goes above the time ("We begin in"), and optional words replace it once
//! the count reaches zero ("Welcome").
//!
//! The format is specified in `docs/format/library-item.md` (Countdowns).

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::SectionId;
use crate::lyrics::SectionType;
use crate::resolve::{ResolvedSlide, ResolvedText, TextSource};
use crate::text::Line;

/// How much larger the time is than the heading.
pub const TIME_SIZE: f64 = 2.0;

/// The longest length a countdown can have: a day.
pub const MAX_SECONDS: f64 = 86_400.0;

/// A countdown's `content`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CountdownContent {
    /// Count down to this time of day, `HH:MM` (24-hour), local time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    /// Or count down for this many seconds from when it is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// A line above the time, such as "We begin in".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    /// Words shown instead of the time once it reaches zero, such as
    /// "Welcome". Without them it stays at 0:00.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<String>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// What a countdown counts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Count {
    /// Down to a time of day, in seconds after midnight.
    Until(u32),
    /// Down for this many seconds from when it is shown.
    For(f64),
    /// No count: the time of day.
    Clock,
}

/// Reads `HH:MM` (24-hour) as seconds after midnight.
#[must_use]
pub fn parse_time_of_day(text: &str) -> Option<u32> {
    let (hours, minutes) = text.trim().split_once(':')?;
    let hours: u32 = hours.parse().ok()?;
    let minutes: u32 = minutes.parse().ok()?;
    (hours < 24 && minutes < 60 && text.trim().len() <= 5).then_some(hours * 3600 + minutes * 60)
}

/// A number of seconds as `m:ss`, or `h:mm:ss` from an hour.
#[must_use]
pub fn remaining_text(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

impl CountdownContent {
    /// What it counts, or `None` when it asks for both a time and a length,
    /// or either does not read.
    #[must_use]
    pub fn count(&self) -> Option<Count> {
        match (&self.until, self.seconds) {
            (Some(_), Some(_)) => None,
            (Some(until), None) => parse_time_of_day(until).map(Count::Until),
            (None, Some(seconds)) => {
                (seconds.is_finite() && seconds > 0.0 && seconds <= MAX_SECONDS)
                    .then_some(Count::For(seconds))
            }
            (None, None) => Some(Count::Clock),
        }
    }

    /// Whole seconds left at `now` (seconds after local midnight), `elapsed`
    /// seconds after it was shown, rounded up so it starts on the full
    /// length and reaches 0 at the end. `None` for a clock.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to between 0 and a day first"
    )]
    pub fn remaining(&self, now: f64, elapsed: f64) -> Option<u32> {
        let left = match self.count()? {
            Count::Until(until) => f64::from(until) - now,
            Count::For(seconds) => seconds - elapsed,
            Count::Clock => return None,
        };
        Some(left.clamp(0.0, MAX_SECONDS).ceil() as u32)
    }

    /// The time line at `now` and `elapsed` (see [`Self::remaining`]); a
    /// clock shows `clock`, the time of day as the caller formats it.
    #[must_use]
    pub fn time_text(&self, now: f64, elapsed: f64, clock: &str) -> String {
        match self.remaining(now, elapsed) {
            None => clock.to_owned(),
            Some(0) => self
                .finished
                .clone()
                .filter(|f| !f.trim().is_empty())
                .unwrap_or_else(|| remaining_text(0)),
            Some(left) => remaining_text(left),
        }
    }

    /// The one slide a countdown shows: the heading, if any, over `time`.
    /// The words replacing the time at zero show without the heading.
    #[must_use]
    pub fn slide(&self, time: &str) -> ResolvedSlide {
        let mut lines = Vec::new();
        let finished = self.finished.as_deref().is_some_and(|f| f == time);
        if let Some(heading) = self.heading.as_ref().filter(|h| !h.trim().is_empty())
            && !finished
        {
            lines.push(Line::Text(heading.clone()));
        }
        // The time is the point: larger than the heading, which keeps the
        // theme's size.
        let mut run = crate::text::Run::text(time);
        if lines.is_empty() {
            lines.push(Line::Text(time.to_owned()));
        } else {
            run.marks.size = Some(TIME_SIZE);
            lines.push(Line::Runs(vec![run]));
        }
        ResolvedSlide {
            section: SectionId::from("count"),
            section_type: SectionType::Other,
            label: None,
            position: 0,
            occurrence: 0,
            slide_index: 0,
            slide_count: 1,
            primary: ResolvedText {
                language: None,
                source: TextSource::Original,
                lines,
                breaks: Vec::new(),
            },
            secondary: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn countdown(until: Option<&str>, seconds: Option<f64>) -> CountdownContent {
        CountdownContent {
            until: until.map(str::to_owned),
            seconds,
            heading: Some("We begin in".into()),
            finished: Some("Welcome".into()),
            ..CountdownContent::default()
        }
    }

    #[test]
    fn counts_to_a_time_of_day() {
        let to_ten = countdown(Some("10:00"), None);
        assert_eq!(to_ten.count(), Some(Count::Until(36_000)));
        // 9:55:00.4 shows 5:00, then 0 becomes "Welcome".
        assert_eq!(to_ten.time_text(35_700.4, 0.0, ""), "5:00");
        assert_eq!(to_ten.time_text(35_999.5, 0.0, ""), "0:01");
        assert_eq!(to_ten.time_text(36_000.0, 0.0, ""), "Welcome");
        assert_eq!(to_ten.time_text(40_000.0, 0.0, ""), "Welcome");
    }

    #[test]
    fn counts_for_a_length_and_shows_a_clock() {
        let five = countdown(None, Some(300.0));
        assert_eq!(five.time_text(0.0, 0.0, ""), "5:00");
        assert_eq!(five.time_text(0.0, 299.2, ""), "0:01");
        let hour = countdown(None, Some(3725.0));
        assert_eq!(hour.time_text(0.0, 0.0, ""), "1:02:05");
        let clock = countdown(None, None);
        assert_eq!(clock.count(), Some(Count::Clock));
        assert_eq!(clock.time_text(1.0, 1.0, "10:42 am"), "10:42 am");
    }

    #[test]
    fn refuses_both_or_unreadable_counts() {
        assert_eq!(countdown(Some("10:00"), Some(60.0)).count(), None);
        assert_eq!(countdown(Some("25:00"), None).count(), None);
        assert_eq!(countdown(Some("ten"), None).count(), None);
        assert_eq!(countdown(None, Some(0.0)).count(), None);
        assert_eq!(parse_time_of_day("9:05"), Some(9 * 3600 + 300));
    }

    #[test]
    fn the_slide_puts_the_heading_over_the_time() {
        let five = countdown(None, Some(300.0));
        let lines = |slide: ResolvedSlide| -> Vec<String> {
            slide.primary.lines.iter().map(Line::plain_text).collect()
        };
        assert_eq!(lines(five.slide("5:00")), ["We begin in", "5:00"]);
        assert_eq!(lines(five.slide("Welcome")), ["Welcome"]);
    }
}
