//! The GPU slide renderer and compositor.
//!
//! - [`Gpu`] sets up the one wgpu device that the interface, the renderer and
//!   every output share, with the [`SubmitGate`] that serialises queue
//!   submissions against surface reconfiguration.
//! - [`SlideRenderer`] lays slides out with parley and draws them with vello
//!   into [`Layer`] textures; [`SlideCache`] keeps them per output size.
//! - [`Compositor`] puts each side's background (a colour, NV12 video
//!   converted to RGB, or a still image) under its slide layer and runs the
//!   [`Transition`] between the two sides, then fades to black.
//!   [`Filters`] apply a [`FilterChain`] to a layer once, when it is cached.
//! - [`ScreenState`] tracks what an output shows over time.
//! - [`Readback`] and [`HeadlessRenderer`] turn frames into pixels and PNGs
//!   without a window.
//!
//! A [`Slide`] is the main text and an optional second language, each made
//! of formatted spans and chords, over one simple placeholder style
//! ([`SlideStyle`]). [`content`] builds slides from library items, applying
//! reusable styles; [`text`] lays them out with parley, [`fit`] sizes text to
//! its box (with balanced lines and one size per item), and [`fonts`] holds
//! the bundled fonts and the fonts themes embed. M3 replaces the single
//! placeholder with layered themes.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixel and timing arithmetic converts between u32, f32 and f64 throughout"
)]

pub mod alert;
pub mod cache;
pub mod caps;
pub mod compositor;
pub mod content;
pub mod filter;
pub mod fit;
pub mod fonts;
pub mod gpu;
pub mod headless;
pub mod passage;
mod pictures;
pub mod print;
pub mod readback;
pub mod renderer;
pub mod slide;
pub mod split;
pub mod text;
pub mod theme;
pub mod thumbnail;
pub mod transition;
pub mod video;

pub use alert::{
    AlertLook, AlertPlace, AlertScroll, Overlay, OverlayLayers, Ticker, alert_band, alert_overlay,
};
pub use cache::SlideCache;
pub use caps::Caps;
pub use compositor::{
    BackgroundRef, Compositor, Frame, Side, TickerFrame, TransitionShader, shader_for,
};
pub use content::{ItemStyles, SlideLook};
pub use filter::{Filter, FilterChain, Filters};
pub use fit::{FitMode, FitOutcome, FitSpec, SizeGroup, TextFrame, VerticalAlign};
pub use fonts::{BUNDLED, FontError, FontOrigin, FontReport, FontScope, UsedFont};
pub use gpu::{Gpu, GpuError, SubmitGate};
pub use headless::{HeadlessError, HeadlessRenderer};
pub use readback::{READBACK_FORMAT, Readback, ReadbackError, RgbaImage};
pub use renderer::{LAYER_FORMAT, Layer, Pipeline, RenderError, SlideRenderer};
pub use slide::{
    AnimatedGradient, Chord, ChordDisplay, ChordStyle, Drawn, DrawnSlide, GradientEffect,
    MAX_GRADIENT_STOPS, Rgba, Script, SecondaryStyle, ShadowStyle, Slide, SlideStyle, Span,
    SpanStyle, TextAlign, TextBlock, TextLine, TextRole,
};
pub use theme::{
    AssetSource, BackgroundFeed, BackgroundVideo, DeckSource, ExportText, FolderAssets, NoAssets,
    SlideTheme, ThemePart, ThemeSpec, ThemeTarget, artwork, background_feed, background_video,
    background_video_placement, build_deck, deck_fits, deck_flow, export_texts, logo_slide,
    loop_place, screen_number_slide, transition_of,
};
pub use transition::{
    Axis, Background, Corner, DEFAULT_FADE, Direction, Easing, Picture, RevealShape, ScreenState,
    Transition, TransitionKind,
};
pub use video::{LatestPicture, Nv12Frame, TestPattern, VideoFrames};

/// Re-exported so dependants use exactly the pinned wgpu.
pub use wgpu;
