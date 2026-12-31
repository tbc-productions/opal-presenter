//! Output windows: one window and one render thread per screen.
//!
//! [`OutputSystem`] opens output windows on Slint's event loop through the
//! bridge in `opal_ui::wgpu_bridge`, starts a render thread for each, and
//! takes commands from any thread: show a slide, blank to black, set the
//! fade duration, show a video, take a screenshot.
//!
//! The output rules in `docs/architecture.md` are built in:
//!
//! - Every queue submission and surface reconfiguration goes through the
//!   shared [`opal_render::SubmitGate`], and the bridge hooks close or enter
//!   it around Slint's own GPU work.
//! - Render threads never call winit.
//! - On macOS an output covering a monitor is a borderless window at a
//!   raised level, not a native fullscreen Space.
//!
//! Because render threads never wait for the event loop, outputs keep
//! presenting (fades and video included) while the interface thread is
//! busy. See `docs/testing/outputs.md`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixel and timing arithmetic converts between u32, f32 and f64 throughout"
)]

pub mod drawn;
pub mod fitting;
pub mod link;
pub mod media;
pub mod pointer_guard;
pub mod printing;
pub mod slides_file;
pub mod stats;
pub mod types;

mod frameless;
#[cfg(target_os = "macos")]
mod macos;
mod monitors;
mod preview;
mod render_thread;
mod system;

pub use drawn::SlideDrawer;
pub use fitting::VerseFit;
pub use link::{HeadlessOutputs, LinkConfig, OutputLink, PreviewPlay, main_output_deck};
pub use media::{MediaFiles, MediaThumbnails, PdfPageDrawer, PdfTextReader};
pub use preview::PreviewFrames;
pub use printing::OrderPrinter;
pub use slides_file::SlidesWriter;
pub use stats::FrameStats;
pub use system::{OutputSystem, PREVIEW_FORMAT, SCREENSHOT_TIMEOUT, preview_texture};
pub use types::{
    FrameSink, MonitorInfo, OutputConfig, OutputError, OutputEvent, OutputId, OutputKey,
    OutputStatus, Placement, StreamConfig,
};
