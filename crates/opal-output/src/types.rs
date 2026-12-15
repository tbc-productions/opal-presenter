//! The public types of the output API.

use std::fmt;

/// Identifies one output for as long as the process runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OutputId(pub u32);

impl fmt::Display for OutputId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "output {}", self.0)
    }
}

/// A monitor as the operating system reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorInfo {
    /// Position in the list returned by [`crate::OutputSystem::monitors`].
    /// Stable while the monitor arrangement does not change.
    pub index: usize,
    /// The monitor's name, if the system gives one. Two identical monitors
    /// may share a name.
    pub name: Option<String>,
    /// Top-left corner on the desktop, in physical pixels.
    pub position: (i32, i32),
    /// Size in physical pixels.
    pub size: (u32, u32),
    /// Physical pixels per logical pixel.
    pub scale_factor: f64,
    /// Refresh rate in hertz, if known.
    pub refresh_hz: Option<f64>,
    /// True for the main display (the one with the menu bar on macOS).
    pub is_primary: bool,
}

/// Where an output window goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Placement {
    /// Covers the whole monitor with the given index, with no border, above
    /// the menu bar and Dock. On macOS this is a plain borderless window at
    /// a raised level, not a native fullscreen Space (output rule 3).
    ///
    /// The live output never covers the operator's main window: while the
    /// main window is on that monitor (and always when there is only one),
    /// the output sits in an ordinary window there instead, and covers the
    /// monitor once the main window moves to another screen.
    Monitor(usize),
    /// Covers part of the monitor with the given index, with no border,
    /// above the menu bar and Dock: for an LED wall driven by part of a
    /// screen. `area` is the part's left, top, width and height as
    /// fractions of the monitor.
    Region {
        /// The monitor's index.
        monitor: usize,
        /// Left, top, width and height, as fractions of the monitor.
        area: (f64, f64, f64, f64),
    },
    /// An ordinary window, for rehearsal and testing.
    Window {
        /// Inner size in logical pixels.
        size: (f64, f64),
        /// Top-left corner in logical pixels, or `None` to let the system
        /// choose.
        position: Option<(f64, f64)>,
    },
    /// No window: frames drawn at a steady rate and handed to a sink, such
    /// as an NDI stream. It opens without the event loop and works with no
    /// screen at all.
    Stream(StreamConfig),
}

/// How a windowless output draws: its size, how often, and where each
/// frame goes.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamConfig {
    /// Width and height in pixels.
    pub size: (u32, u32),
    /// Frames each second, as a numerator and denominator (30000/1001 for
    /// 29.97).
    pub frame_rate: (u32, u32),
    /// Takes each frame drawn.
    pub sink: FrameSink,
    /// Frames keep the picture's transparency, in straight alpha, instead
    /// of being drawn over black.
    pub alpha: bool,
}

/// Where a windowless output's frames go. Called on the output's render
/// thread, so it must not wait long: a slow sink holds up the next frame.
#[derive(Clone)]
pub struct FrameSink(pub std::sync::Arc<dyn Fn(opal_render::RgbaImage) + Send + Sync>);

impl FrameSink {
    /// A sink that calls `send` with each frame.
    pub fn new(send: impl Fn(opal_render::RgbaImage) + Send + Sync + 'static) -> Self {
        Self(std::sync::Arc::new(send))
    }
}

impl std::fmt::Debug for FrameSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FrameSink")
    }
}

impl PartialEq for FrameSink {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

/// How to open an output.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputConfig {
    /// The window title, shown in window lists. The caller localises it
    /// (message `output-window-title` in `i18n/en-AU/output.ftl`).
    pub title: String,
    /// Where the window goes.
    pub placement: Placement,
}

/// A key pressed while an output window has focus. Outputs do nothing with
/// keys themselves; the application decides what they mean.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputKey {
    /// Left arrow.
    ArrowLeft,
    /// Right arrow.
    ArrowRight,
    /// Up arrow.
    ArrowUp,
    /// Down arrow.
    ArrowDown,
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
    /// Space bar.
    Space,
    /// Return or Enter.
    Enter,
    /// Escape.
    Escape,
    /// A key that produces text, lower-cased where that makes sense.
    Character(String),
}

/// Something that happened to an output, delivered on the event loop's
/// thread.
#[derive(Clone, Debug, PartialEq)]
pub enum OutputEvent {
    /// The window is open and its render thread is running.
    Opened {
        /// Size in physical pixels.
        size: (u32, u32),
    },
    /// The output could not be opened.
    Failed(OutputError),
    /// The window changed size.
    Resized {
        /// New size in physical pixels.
        size: (u32, u32),
    },
    /// A key was pressed in the output window.
    Key(OutputKey),
    /// The output's monitor was disconnected. The window is hidden and the
    /// output keeps running (screenshots still work) until the monitor
    /// returns or the output is closed.
    MonitorLost,
    /// The monitor came back and the output covers it again.
    MonitorRestored,
    /// The operator's main window moved onto the output's screen, so the
    /// output now sits in an ordinary window there (`false`), or moved off
    /// it, so the output covers its screen again (`true`).
    CoversScreen(bool),
    /// The user asked to close the window (for example with Cmd+W). The
    /// output stays open until [`crate::OutputSystem::close`] is called.
    CloseRequested,
    /// The output has closed and its render thread has finished.
    Closed,
}

/// Where an output is in its life.
#[derive(Clone, Debug, PartialEq)]
pub enum OutputStatus {
    /// Waiting for the event loop to create the window.
    Opening,
    /// Showing frames.
    Open {
        /// Size in physical pixels.
        size: (u32, u32),
    },
    /// Its monitor is disconnected; the window is hidden until it returns.
    MonitorLost,
    /// Could not be opened.
    Failed(OutputError),
    /// Closed, or closing.
    Closed,
}

/// Why an output operation failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputError {
    /// No output has this id.
    NoSuchOutput(OutputId),
    /// No monitor has this index.
    MonitorNotFound(usize),
    /// The window could not be created.
    Window(String),
    /// The window's GPU surface could not be created or has no usable format.
    Surface(String),
    /// The output closed before it could answer.
    Closed,
    /// The output did not answer in time.
    Timeout,
    /// A slide could not be drawn or the frame could not be read back.
    Render(String),
}

impl OutputError {
    /// The Fluent message for this error in `i18n/en-AU/output.ftl`, for
    /// showing it to users.
    #[must_use]
    pub fn message_id(&self) -> &'static str {
        match self {
            Self::NoSuchOutput(_) => "output-error-no-such-output",
            Self::MonitorNotFound(_) => "output-error-monitor-not-found",
            Self::Window(_) => "output-error-window",
            Self::Surface(_) => "output-error-surface",
            Self::Closed => "output-error-closed",
            Self::Timeout => "output-error-timeout",
            Self::Render(_) => "output-error-render",
        }
    }
}

impl fmt::Display for OutputError {
    /// English text for logs. Use [`OutputError::message_id`] for users.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchOutput(id) => write!(f, "{id} does not exist"),
            Self::MonitorNotFound(index) => write!(f, "monitor {index} was not found"),
            Self::Window(why) => write!(f, "could not create the output window: {why}"),
            Self::Surface(why) => write!(f, "could not draw to the output window: {why}"),
            Self::Closed => f.write_str("the output closed"),
            Self::Timeout => f.write_str("the output did not respond in time"),
            Self::Render(why) => write!(f, "rendering failed: {why}"),
        }
    }
}

impl std::error::Error for OutputError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_error_has_a_message_in_the_fluent_file() {
        let ftl = include_str!("../../../i18n/en-AU/output.ftl");
        for error in [
            OutputError::NoSuchOutput(OutputId(1)),
            OutputError::MonitorNotFound(2),
            OutputError::Window(String::new()),
            OutputError::Surface(String::new()),
            OutputError::Closed,
            OutputError::Timeout,
            OutputError::Render(String::new()),
        ] {
            let id = error.message_id();
            assert!(
                ftl.lines().any(|line| line.starts_with(&format!("{id} ="))),
                "{id} is missing from output.ftl"
            );
        }
        assert!(ftl.contains("output-window-title ="));
    }
}
