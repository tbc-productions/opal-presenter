//! The single-writer core: command dispatch, undo, preview and live state, timers and autosave.
//!
//! The core is a tokio task that owns all application state. Everything else
//! talks to it through a [`CoreHandle`]:
//!
//! ```
//! # #[tokio::main(flavor = "current_thread")]
//! # async fn main() -> Result<(), opal_api::ApiError> {
//! use opal_api::{GetLiveState, LoadSlides, NextSlide};
//!
//! let core = opal_core::CoreBuilder::new().spawn();
//! let mut events = core.subscribe();
//!
//! core.dispatch(LoadSlides { slides: vec!["Amazing grace".into(), "How sweet the sound".into()] })
//!     .await?;
//! core.dispatch(NextSlide {}).await?;
//!
//! let live = core.ask(GetLiveState {}).await?;
//! assert_eq!(live.index, Some(1));
//! assert_eq!(events.recv().await.unwrap().revision, 1);
//! # Ok(())
//! # }
//! ```
//!
//! - **One writer.** The actor handles one command at a time, so the
//!   interface, shortcuts and MCP never race. Handling is synchronous and
//!   never waits on IO.
//! - **Events.** Every change is broadcast as an
//!   [`EventRecord`](opal_api::EventRecord) stamped with the new revision.
//! - **Undo.** Commands marked `undoable` are recorded; live navigation and
//!   blanking are not (see `history.rs`).
//! - **Ports.** What the core needs from crates it must not depend on, such
//!   as screenshots from the outputs, comes through the traits in [`ports`].
//! - **Items.** `live.load_item` (temporary until services) reads an item
//!   through [`ports::ItemPort`] and shows its slides; outputs follow the
//!   formatted slides with [`CoreHandle::live_item`].

mod actor;
mod alerts;
mod autosave;
mod bible_usage;
mod cloud;
mod file_details;
mod history;
mod item_preview;
pub mod items;
mod layout;
mod library;
mod links;
pub mod loops;
mod plugins;
pub mod ports;
pub mod scripture;
pub mod service_name;
mod settings_file;
mod shared;
mod shows;
mod state;
mod thumbnails;
mod tour;
pub mod updates;
mod usage;
mod versions;

pub use actor::{CoreBuilder, CoreHandle};

/// The stack each of the core's threads gets: the runtime's workers (where
/// the state actor and the handle's work run) and the library lane.
///
/// A command goes a few calls deep through large functions (one arm per
/// command), and an unoptimised build keeps a frame's every slot apart, so
/// the default 2 MB (1 MB on a Windows main thread) is closer than it looks.
/// The handle builds the futures it awaits on the heap (see `actor.rs`),
/// which keeps a command well under 1 MB in a debug build; this is room to
/// spare on top of that, not the fix.
pub const STACK_SIZE: usize = 8 << 20;
