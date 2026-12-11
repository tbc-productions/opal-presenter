//! The loop bars in Live and Preview: in the media strip's place while a
//! loop shows there. Play or pause, start again, how far the slide has
//! got, Repeat for this showing and (Live only) Stop run
//! `live.control_loop` and `preview.control_loop`. Where the loop is comes
//! from `looping` in `live.state` and `preview.state`, and `loop_changed`;
//! between those reports the bar counts on by itself, a few times a
//! second, while the loop plays.

use std::time::{Duration, Instant};

use opal_api::{
    Command, ControlLoop, LiveItem, LoopAction, LoopSlideTime, LoopStatus, PreviewControlLoop,
};
use opal_i18n::Localiser;
use slint::{ComponentHandle, SharedString};

use super::Operator;
use crate::{LoopBarModel, LoopBarState};

/// How often a playing loop's bar moves on.
const TICK: Duration = Duration::from_millis(200);

/// A loop shown in Live or Preview, as last reported.
#[derive(Clone)]
struct Shown {
    status: LoopStatus,
    /// When it was reported.
    at: Instant,
    /// How long each of its slides shows.
    times: Vec<LoopSlideTime>,
    /// The item showing has sound.
    sound: bool,
}

impl Shown {
    /// Whether its time runs on.
    const fn running(&self) -> bool {
        !self.status.paused && !self.status.finished
    }
}

/// What the loop bars know beyond their model.
#[derive(Default)]
pub(super) struct LoopBarView {
    live: Option<Shown>,
    preview: Option<Shown>,
}

/// The bar for `shown` at `now`, in Preview (`preview`) or Live.
#[allow(clippy::cast_possible_truncation, reason = "seconds shown on a bar")]
fn bar_state(text: &Localiser, shown: &Shown, preview: bool, now: Instant) -> LoopBarState {
    let status = &shown.status;
    let extra = if shown.running() {
        now.saturating_duration_since(shown.at).as_secs_f64()
    } else {
        0.0
    };
    let seconds = status.elapsed + extra;
    let duration = status.remaining.map_or(0.0, |left| status.elapsed + left);
    let number = (status.item + 1).to_string();
    let count = status.items.to_string();
    let place = match status.rounds {
        Some(rounds) => text.text_with(
            "live-loop-place-round",
            &[
                ("number", &number),
                ("count", &count),
                ("round", &status.round.to_string()),
                ("rounds", &rounds.to_string()),
            ],
        ),
        None => text.text_with("live-loop-place", &[("number", &number), ("count", &count)]),
    };
    // Waiting at the start in Preview: how long a round takes, when that
    // is known.
    let waiting = preview
        && status.paused
        && !status.finished
        && status.slide == 0
        && status.round == 1
        && status.elapsed < 0.05;
    let round_length = if waiting {
        shown
            .times
            .iter()
            .map(|time| time.seconds)
            .sum::<Option<f64>>()
            .map_or_else(String::new, |length| {
                text.text_with(
                    "live-loop-round-length",
                    &[("length", &super::service_loops::length_words(text, length))],
                )
            })
    } else {
        String::new()
    };
    LoopBarState {
        shown: true,
        paused: status.paused || status.finished,
        repeat: status.repeat,
        seconds: seconds as f32,
        duration: duration as f32,
        place: place.into(),
        round_left: status
            .round_remaining
            .map_or(-1.0, |left| (left - extra).max(0.0) as f32),
        round_length: round_length.into(),
        sound: shown.sound,
    }
}

/// The command for a loop bar's `action` (as `control` numbers them).
fn loop_action(action: i32) -> Option<(LoopAction, Option<bool>)> {
    Some(match action {
        0 => (LoopAction::Play, None),
        1 => (LoopAction::Pause, None),
        2 => (LoopAction::Restart, None),
        3 => (LoopAction::Stop, None),
        4 => (LoopAction::Repeat, Some(true)),
        5 => (LoopAction::Repeat, Some(false)),
        _ => return None,
    })
}

impl Operator {
    pub(super) fn set_loop_bar_texts(&self) {
        let model = self.window.global::<LoopBarModel<'_>>();
        let t = |id: &str| -> SharedString { self.text.text(id).into() };
        model.set_play_text(t("live-loop-play"));
        model.set_pause_text(t("live-loop-pause"));
        model.set_restart_text(t("live-loop-restart"));
        model.set_repeat_text(t("live-loop-repeat"));
        model.set_stop_text(t("live-loop-stop"));
        model.set_round_left_text(t("live-loop-round-left"));
        model.set_round_left_label(t("live-loop-round-left-label"));
        model.set_position_label(t("live-loop-position"));
        model.set_label(t("live-loop-label"));
    }

    pub(super) fn connect_loop_bar(&self) {
        let weak = self.this.clone();
        self.window
            .global::<LoopBarModel<'_>>()
            .on_control(move |preview, action| {
                opal_crash::guard(|| {
                    let Some(operator) = weak.upgrade() else {
                        return;
                    };
                    let Some((action, on)) = loop_action(action) else {
                        return;
                    };
                    let command: Command = if preview {
                        PreviewControlLoop { action, on }.into()
                    } else {
                        ControlLoop { action, on }.into()
                    };
                    operator.dispatch(command);
                });
            });
    }

    /// Shows the loop in Preview (`preview`) or Live, from its state:
    /// where it is (`None` when no loop shows there), its slides' times,
    /// and whether the item showing has sound.
    pub(super) fn show_loop_bar(
        &self,
        preview: bool,
        status: Option<LoopStatus>,
        item: Option<&LiveItem>,
        sound: bool,
    ) {
        let shown = status.map(|status| Shown {
            status,
            at: Instant::now(),
            times: item.map_or_else(Vec::new, |item| item.loop_slides.clone()),
            sound,
        });
        {
            let mut view = self.loop_bar.borrow_mut();
            if preview {
                view.preview = shown;
            } else {
                view.live = shown;
            }
        }
        self.loop_bar_tick();
    }

    /// The item showing in the loop in Preview or Live has sound, or not
    /// (its video started, or stopped).
    pub(super) fn loop_bar_sound(&self, preview: bool, sound: bool) {
        let changed = {
            let mut view = self.loop_bar.borrow_mut();
            let shown = if preview {
                view.preview.as_mut()
            } else {
                view.live.as_mut()
            };
            shown.is_some_and(|shown| std::mem::replace(&mut shown.sound, sound) != sound)
        };
        if changed {
            self.loop_bar_tick();
        }
    }

    /// Shows both bars as they are now, and keeps them counting while
    /// either loop plays.
    fn loop_bar_tick(&self) {
        let now = Instant::now();
        let model = self.window.global::<LoopBarModel<'_>>();
        let running = {
            let view = self.loop_bar.borrow();
            let state = |shown: Option<&Shown>, preview: bool| {
                shown.map_or_else(LoopBarState::default, |shown| {
                    bar_state(&self.text, shown, preview, now)
                })
            };
            model.set_live(state(view.live.as_ref(), false));
            model.set_preview(state(view.preview.as_ref(), true));
            view.live.as_ref().is_some_and(Shown::running)
                || view.preview.as_ref().is_some_and(Shown::running)
        };
        if !running {
            self.loop_timer.stop();
        } else if !self.loop_timer.running() {
            let weak = self.this.clone();
            self.loop_timer
                .start(slint::TimerMode::Repeated, TICK, move || {
                    opal_crash::guard(|| {
                        if let Some(operator) = weak.upgrade() {
                            operator.loop_bar_tick();
                        }
                    });
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text() -> Localiser {
        crate::text::localiser()
    }

    fn status(paused: bool) -> LoopStatus {
        LoopStatus {
            slide: 1,
            item: 1,
            items: 8,
            round: 1,
            rounds: Some(3),
            elapsed: 2.0,
            remaining: Some(6.0),
            round_remaining: Some(108.0),
            paused,
            repeat: true,
            finished: false,
        }
    }

    fn shown(status: LoopStatus) -> Shown {
        Shown {
            status,
            at: Instant::now(),
            times: vec![
                LoopSlideTime {
                    seconds: Some(8.0),
                    until_end: false,
                };
                4
            ],
            sound: false,
        }
    }

    #[test]
    fn the_bar_says_where_the_loop_is_and_counts_on() {
        let text = text();
        let shown = shown(status(false));
        let state = bar_state(&text, &shown, false, shown.at + Duration::from_secs(1));
        assert_eq!(state.place, "2 of 8 · Round 1 of 3");
        assert!((state.seconds - 3.0).abs() < 0.01);
        assert!((state.duration - 8.0).abs() < 0.01);
        assert!((state.round_left - 107.0).abs() < 0.01);
        assert!(!state.paused);
        assert_eq!(state.round_length, "");
    }

    #[test]
    fn a_paused_loop_keeps_still() {
        let text = text();
        let shown = shown(status(true));
        let state = bar_state(&text, &shown, false, shown.at + Duration::from_secs(5));
        assert!((state.seconds - 2.0).abs() < 0.01);
        assert!(state.paused);
    }

    #[test]
    fn preview_waits_at_the_start_with_the_length_of_a_round() {
        let text = text();
        let mut waiting = status(true);
        waiting.slide = 0;
        waiting.item = 0;
        waiting.elapsed = 0.0;
        waiting.rounds = None;
        let state = bar_state(&text, &shown(waiting), true, Instant::now());
        assert_eq!(state.place, "1 of 8");
        assert_eq!(state.round_length, "32 sec per round");
    }

    #[test]
    fn bar_actions_become_commands() {
        assert_eq!(loop_action(0), Some((LoopAction::Play, None)));
        assert_eq!(loop_action(4), Some((LoopAction::Repeat, Some(true))));
        assert_eq!(loop_action(5), Some((LoopAction::Repeat, Some(false))));
        assert_eq!(loop_action(6), None);
    }
}
