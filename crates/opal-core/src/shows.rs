//! Presentations shown in their own app (PowerPoint, Keynote).
//!
//! The show is started before the item goes live (see
//! `CoreHandle::open_show`), so the deck has one slide for each of the
//! presentation's. Then:
//!
//! - moving through the slides moves the app's show instead
//!   ([`step_for`]), and the live slide follows wherever the app got to:
//!   "next" in PowerPoint may play an animation rather than change slide;
//! - [`follow`] watches the app, so the live slide also follows a clicker
//!   or keyboard aimed at the app, and stops the show once something else
//!   goes live.

use std::sync::Arc;
use std::time::Duration;

use opal_api::{ApiError, Command, GoToSlide};
use tokio::sync::{mpsc, watch};

use crate::actor::Message;
use crate::items::DeckItem;
use crate::ports::{ShowPort, ShowStep};

/// How often the app is asked where its show is.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// The move in the app's show that `command` stands for, when the live
/// item is shown in its own app.
pub(crate) fn step_for(command: &Command, live: &DeckItem) -> Result<Option<ShowStep>, ApiError> {
    let Some(item) = live.as_ref().filter(|item| item.info.shown_in.is_some()) else {
        return Ok(None);
    };
    Ok(match command {
        Command::NextSlide(_) => Some(ShowStep::Next),
        Command::PreviousSlide(_) => Some(ShowStep::Previous),
        Command::GoToSlide(GoToSlide { index }) => {
            let count = item.texts.len();
            if *index >= count {
                return Err(ApiError::SlideOutOfRange {
                    index: *index,
                    count,
                });
            }
            Some(ShowStep::Slide(
                u32::try_from(index + 1).unwrap_or(u32::MAX),
            ))
        }
        _ => None,
    })
}

/// Follows the app's show while one is live, and stops it when something
/// else goes live or the core stops.
pub(crate) async fn follow(
    port: Arc<dyn ShowPort>,
    mut live: watch::Receiver<DeckItem>,
    requests: mpsc::WeakSender<Message>,
) {
    let mut showing = false;
    let mut look = tokio::time::interval(LOOK_EVERY);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            changed = live.changed() => {
                if changed.is_err() {
                    break;
                }
                let now = live
                    .borrow_and_update()
                    .as_ref()
                    .is_some_and(|item| item.info.shown_in.is_some());
                if showing && !now {
                    port.stop().await;
                }
                showing = now;
            }
            _ = look.tick(), if showing => {
                let Some(place) = port.place().await else {
                    continue;
                };
                let Some(requests) = requests.upgrade() else {
                    break;
                };
                let _ = requests.send(Message::ShowMoved { place, reply: None }).await;
            }
        }
    }
    if showing {
        port.stop().await;
    }
}
