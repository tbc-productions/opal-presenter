//! Alerts on air: the one showing, those waiting their turn, and when each
//! hides by itself. Saved alerts and the alert style are settings; this is
//! what the core does with them when an alert is shown.
//!
//! An alert that hides by itself (after its seconds, or once scrolling
//! words have crossed the screen enough times) makes the next one wait its
//! turn. One that stays until hidden is simply replaced. Hiding takes the
//! alert off and drops any waiting.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use opal_api::{
    ALERT_MAX_CHARS, ALERT_PLACEHOLDER, AlertStyle, Event, SavedAlert, ShownAlert,
    fill_placeholder, scroll_pass_seconds,
};

/// An alert ready to show: its words, look and timing, without its number.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Prepared {
    text: String,
    style: AlertStyle,
    pass_seconds: Option<f64>,
    passes: u32,
    seconds: Option<f64>,
}

impl Prepared {
    /// Makes `text` ready to show in `style`, filling any `<>` with
    /// `value`. `seconds`, when given, replaces the style's time for words
    /// that stand still. Returns what is wrong, for the caller to report.
    pub(crate) fn new(
        text: &str,
        value: Option<&str>,
        style: &AlertStyle,
        seconds: Option<f64>,
    ) -> Result<Self, String> {
        // One line: the band holds a single line of words.
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return Err("the alert has no words".into());
        }
        let value = value.map(str::trim).filter(|value| !value.is_empty());
        let text = if text.contains(ALERT_PLACEHOLDER) {
            let Some(value) = value else {
                return Err(format!(
                    "the alert has a {ALERT_PLACEHOLDER} for a name or number: give `value`"
                ));
            };
            fill_placeholder(&text, value)
        } else {
            text
        };
        if text.chars().count() > ALERT_MAX_CHARS {
            return Err(format!(
                "the alert is longer than {ALERT_MAX_CHARS} characters"
            ));
        }
        if seconds.is_some_and(|s| !(1.0..=3600.0).contains(&s)) {
            return Err("seconds must be between 1 and 3600".into());
        }
        let (pass_seconds, passes, seconds) = if style.scroll {
            let pass = scroll_pass_seconds(&text, style.size);
            let passes = style.repeat.clamp(1, 10);
            (Some(pass), passes, Some(pass * f64::from(passes)))
        } else {
            let seconds = seconds.or_else(|| (style.seconds > 0).then(|| f64::from(style.seconds)));
            (None, 0, seconds)
        };
        Ok(Self {
            text,
            style: style.clone(),
            pass_seconds,
            passes,
            seconds,
        })
    }

    /// The words as they will show.
    #[cfg(test)]
    pub(crate) fn text(&self) -> &str {
        &self.text
    }
}

#[derive(Debug, Clone)]
struct OnAir {
    shown: ShownAlert,
    until: Option<Instant>,
}

/// The alert on air and those waiting.
#[derive(Debug, Default)]
pub(crate) struct AlertDesk {
    on_air: Option<OnAir>,
    waiting: VecDeque<Prepared>,
    /// How many alerts have gone on air, for each one's number.
    count: u64,
}

impl AlertDesk {
    /// Shows `alert` at `now`, or queues it behind one that will hide by
    /// itself. Returns whether anything changed.
    pub(crate) fn show(&mut self, alert: Prepared, now: Instant) -> bool {
        match &self.on_air {
            Some(on_air) if on_air.until.is_some() => self.waiting.push_back(alert),
            _ => self.put_on_air(alert, now),
        }
        true
    }

    /// Takes the alert off and drops any waiting. Returns whether anything
    /// changed.
    pub(crate) fn hide(&mut self) -> bool {
        let changed = self.on_air.is_some() || !self.waiting.is_empty();
        self.on_air = None;
        self.waiting.clear();
        changed
    }

    /// When the alert on air hides by itself, if it does.
    pub(crate) fn due(&self) -> Option<Instant> {
        self.on_air.as_ref().and_then(|on_air| on_air.until)
    }

    /// Hides the alert on air if it is due at `now`, and shows the next
    /// waiting. Returns whether anything changed.
    pub(crate) fn on_due(&mut self, now: Instant) -> bool {
        if self.due().is_none_or(|until| until > now) {
            return false;
        }
        self.on_air = None;
        if let Some(next) = self.waiting.pop_front() {
            self.put_on_air(next, now);
        }
        true
    }

    fn put_on_air(&mut self, alert: Prepared, now: Instant) {
        self.count += 1;
        let until = alert
            .seconds
            .map(|seconds| now + Duration::from_secs_f64(seconds));
        self.on_air = Some(OnAir {
            shown: ShownAlert {
                text: alert.text,
                style: alert.style,
                pass_seconds: alert.pass_seconds,
                passes: alert.passes,
                seconds: alert.seconds,
                number: self.count,
            },
            until,
        });
    }

    /// The alert on air.
    pub(crate) fn shown(&self) -> Option<&ShownAlert> {
        self.on_air.as_ref().map(|on_air| &on_air.shown)
    }

    /// The words of each alert waiting, in order.
    pub(crate) fn waiting(&self) -> Vec<String> {
        self.waiting
            .iter()
            .map(|alert| alert.text.clone())
            .collect()
    }

    /// The event announcing the desk as it is now.
    pub(crate) fn event(&self) -> Event {
        Event::AlertChanged {
            alert: self.shown().map(|shown| shown.text.clone()),
            shown: self.shown().cloned(),
            waiting: self.waiting(),
        }
    }
}

/// Words for a saved alert: trimmed, on one line, and not too long.
pub(crate) fn saved_text(text: &str) -> Result<String, String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err("the alert has no words".into());
    }
    if text.chars().count() > ALERT_MAX_CHARS {
        return Err(format!(
            "the alert is longer than {ALERT_MAX_CHARS} characters"
        ));
    }
    Ok(text)
}

/// An id for a new saved alert, unlike any in `saved`.
pub(crate) fn new_id(saved: &[SavedAlert]) -> String {
    let next = saved
        .iter()
        .filter_map(|alert| alert.id.parse::<u64>().ok())
        .max()
        .map_or(1, |most| most + 1);
    next.to_string()
}

/// Whether `colour` reads as `#RRGGBB`, or `#RRGGBBAA` when `alpha`.
pub(crate) fn is_colour(colour: &str, alpha: bool) -> bool {
    let Some(hex) = colour.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 6 || (alpha && hex.len() == 8)) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> AlertStyle {
        AlertStyle::default()
    }

    fn prepared(text: &str) -> Prepared {
        Prepared::new(text, None, &style(), None).unwrap()
    }

    #[test]
    fn placeholders_are_filled_in() {
        let alert =
            Prepared::new("Parents of <> to the nursery", Some(" 42 "), &style(), None).unwrap();
        assert_eq!(alert.text(), "Parents of 42 to the nursery");
        // A placeholder needs a value.
        assert!(Prepared::new("Parents of <>", None, &style(), None).is_err());
        assert!(Prepared::new("Parents of <>", Some("  "), &style(), None).is_err());
        // A value without a placeholder is left out.
        assert_eq!(
            Prepared::new("Car lights on", Some("7"), &style(), None)
                .unwrap()
                .text(),
            "Car lights on"
        );
    }

    #[test]
    fn words_go_on_one_line() {
        assert_eq!(prepared("  Car\nlights   on ").text(), "Car lights on");
        assert!(Prepared::new(" \n ", None, &style(), None).is_err());
        assert!(Prepared::new(&"x".repeat(ALERT_MAX_CHARS + 1), None, &style(), None).is_err());
    }

    #[test]
    fn an_alert_stays_until_hidden_unless_timed() {
        let now = Instant::now();
        let mut desk = AlertDesk::default();
        assert!(desk.show(prepared("One"), now));
        assert_eq!(desk.due(), None);
        // Another replaces one that stays.
        desk.show(prepared("Two"), now);
        assert_eq!(desk.shown().unwrap().text, "Two");
        assert_eq!(desk.shown().unwrap().number, 2);
        assert_eq!(desk.waiting(), Vec::<String>::new());
        assert!(desk.hide());
        assert!(desk.shown().is_none());
        assert!(!desk.hide());
    }

    #[test]
    fn a_timed_alert_hides_by_itself_and_the_next_waits_its_turn() {
        let now = Instant::now();
        let mut desk = AlertDesk::default();
        let timed = Prepared::new("First", None, &style(), Some(10.0)).unwrap();
        desk.show(timed, now);
        assert_eq!(desk.due(), Some(now + Duration::from_secs(10)));
        desk.show(prepared("Second"), now + Duration::from_secs(1));
        assert_eq!(desk.shown().unwrap().text, "First");
        assert_eq!(desk.waiting(), ["Second"]);
        // Not yet.
        assert!(!desk.on_due(now + Duration::from_secs(9)));
        // Then the second takes its place, and it stays.
        assert!(desk.on_due(now + Duration::from_secs(10)));
        assert_eq!(desk.shown().unwrap().text, "Second");
        assert_eq!(desk.waiting(), Vec::<String>::new());
        assert_eq!(desk.due(), None);
    }

    #[test]
    fn the_style_sets_the_time_unless_the_command_does() {
        let timed = AlertStyle {
            seconds: 15,
            ..style()
        };
        let now = Instant::now();
        let mut desk = AlertDesk::default();
        desk.show(Prepared::new("A", None, &timed, None).unwrap(), now);
        assert_eq!(desk.due(), Some(now + Duration::from_secs(15)));
        desk.hide();
        desk.show(Prepared::new("A", None, &timed, Some(5.0)).unwrap(), now);
        assert_eq!(desk.due(), Some(now + Duration::from_secs(5)));
        assert!(Prepared::new("A", None, &timed, Some(0.5)).is_err());
    }

    #[test]
    fn scrolling_words_hide_after_their_repeats() {
        let scrolling = AlertStyle {
            scroll: true,
            repeat: 3,
            seconds: 4,
            ..style()
        };
        let alert = Prepared::new("Car with its lights on", None, &scrolling, Some(2.0)).unwrap();
        let pass = alert.pass_seconds.unwrap();
        assert_eq!(alert.passes, 3);
        // The crossings set the time, not the seconds given.
        assert!((alert.seconds.unwrap() - pass * 3.0).abs() < 1e-9);
        let now = Instant::now();
        let mut desk = AlertDesk::default();
        desk.show(alert, now);
        let shown = desk.shown().unwrap();
        assert_eq!(shown.passes, 3);
        assert!(shown.style.scroll);
        let end = now + Duration::from_secs_f64(pass * 3.0);
        assert!(!desk.on_due(end.checked_sub(Duration::from_millis(10)).unwrap()));
        assert!(desk.on_due(end));
        assert!(desk.shown().is_none());
    }

    #[test]
    fn hiding_drops_the_waiting_alerts() {
        let now = Instant::now();
        let mut desk = AlertDesk::default();
        desk.show(
            Prepared::new("First", None, &style(), Some(10.0)).unwrap(),
            now,
        );
        desk.show(prepared("Second"), now);
        assert!(desk.hide());
        assert!(desk.shown().is_none());
        assert_eq!(desk.waiting(), Vec::<String>::new());
        assert!(!desk.on_due(now + Duration::from_secs(20)));
        match desk.event() {
            Event::AlertChanged {
                alert,
                shown,
                waiting,
            } => {
                assert!(alert.is_none() && shown.is_none() && waiting.is_empty());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn saved_alerts_get_new_ids() {
        assert_eq!(new_id(&[]), "1");
        let saved = [
            SavedAlert {
                id: "3".into(),
                text: "A".into(),
            },
            SavedAlert {
                id: "x".into(),
                text: "B".into(),
            },
        ];
        assert_eq!(new_id(&saved), "4");
        assert_eq!(
            saved_text("  Parents of <>\n to the nursery ").unwrap(),
            "Parents of <> to the nursery"
        );
        assert!(saved_text("   ").is_err());
    }

    #[test]
    fn colours_are_checked() {
        assert!(is_colour("#A1B2C3", false));
        assert!(!is_colour("#A1B2C3E6", false));
        assert!(is_colour("#A1B2C3E6", true));
        assert!(!is_colour("A1B2C3", true));
        assert!(!is_colour("#G1B2C3", true));
    }
}
