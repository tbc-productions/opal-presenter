//! The output system: opens output windows on Slint's event loop, starts a
//! render thread for each, and passes commands and events between them and
//! the rest of the program.

use std::collections::HashMap;
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use opal_render::{
    Gpu, Pipeline, RgbaImage, Slide, SlideCache, SlideRenderer, Transition, VideoFrames,
};
use opal_ui::wgpu_bridge::winit::{
    dpi::{LogicalPosition, LogicalSize, PhysicalPosition},
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::{Key, NamedKey},
    monitor::MonitorHandle,
    window::{Window, WindowId},
};
use opal_ui::wgpu_bridge::{self, ExtraWindows};

use crate::monitors;
use crate::render_thread::{self, Command, OutputRenderer, pack_size};
use crate::stats::FrameStats;
use crate::types::{
    MonitorInfo, OutputConfig, OutputError, OutputEvent, OutputId, OutputKey, OutputStatus,
    Placement,
};

/// How long [`OutputSystem::screenshot_png`] waits by default.
pub const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(3);

/// One output: its window, its thread and where it is shown.
#[allow(
    clippy::struct_excessive_bools,
    reason = "each flag is a separate fact about the window"
)]
struct Entry {
    commands: Sender<Command>,
    /// Taken by the event loop when it creates the window.
    receiver: Option<Receiver<Command>>,
    config: OutputConfig,
    status: OutputStatus,
    window: Option<Arc<Window>>,
    size: Arc<AtomicU64>,
    stats: Arc<Mutex<FrameStats>>,
    thread: Option<JoinHandle<()>>,
    closing: bool,
    /// The monitor this output covers, for [`Placement::Monitor`].
    target: Option<MonitorInfo>,
    /// True while that monitor is disconnected and the window is hidden.
    monitor_lost: bool,
    /// True while that monitor is the one the operator's main window is on,
    /// so the output sits in an ordinary window there rather than covering
    /// it (see [`monitors::fit`]).
    windowed: bool,
    /// True while the output steps aside (see [`OutputSystem::set_hidden`]).
    hidden: bool,
    /// Whether the output shows what the audience sees, as against a stage
    /// display. Only audience outputs keep the pointer off their screen
    /// (see [`OutputSystem::set_audience`]).
    audience: bool,
    /// The web page over the output, and whether it is in sight.
    web: Option<(opal_web::WebPage, bool)>,
    /// Pictures of that page, which the render thread draws under it so
    /// Live and screenshots show it too (see [`pump_page_pictures`]).
    page_pictures: Option<Arc<VideoFrames>>,
    /// Where the video on that page had got when last asked, and when.
    page_progress: Option<(opal_web::PageProgress, std::time::Instant)>,
}

impl Entry {
    /// An output that is opening, for the audience until told otherwise.
    fn new(config: OutputConfig) -> Self {
        let (commands, receiver) = mpsc::channel();
        Self {
            commands,
            receiver: Some(receiver),
            config,
            status: OutputStatus::Opening,
            window: None,
            size: Arc::new(AtomicU64::new(0)),
            stats: Arc::new(Mutex::new(FrameStats::default())),
            thread: None,
            closing: false,
            target: None,
            monitor_lost: false,
            windowed: false,
            hidden: false,
            audience: true,
            web: None,
            page_pictures: None,
            page_progress: None,
        }
    }
}

#[derive(Default)]
struct Registry {
    outputs: HashMap<OutputId, Entry>,
    by_window: HashMap<WindowId, OutputId>,
    monitors: Vec<MonitorInfo>,
    /// The screen the operator's main window was last seen on, if known.
    main_screen: Option<MonitorHandle>,
}

struct Shared {
    gpu: Gpu,
    cache: Arc<SlideCache>,
    running: Arc<AtomicBool>,
    next_id: AtomicU32,
    registry: Mutex<Registry>,
    /// Events raised outside the bridge hooks, delivered by them later.
    events: Mutex<Vec<(OutputId, OutputEvent)>>,
    /// Hands pictures of web pages to the thread that uploads them, while
    /// that thread runs (only while a page is shown).
    page_uploads: Mutex<Option<Sender<PageUpload>>>,
}

impl Shared {
    fn registry(&self) -> MutexGuard<'_, Registry> {
        self.registry.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn emit(&self, id: OutputId, event: OutputEvent) {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((id, event));
    }
}

/// How often the monitors are checked for an output whose monitor has gone,
/// or come back. Unplugging usually also moves or resizes the window, which
/// triggers a check at once; this catches the rest, including a monitor
/// being plugged back in.
const MONITOR_CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// Asks the event loop to check the monitors every second while any output
/// covers a monitor. Stops when the output system shuts down or is dropped.
fn spawn_monitor_watch(shared: Weak<Shared>) {
    let spawned = std::thread::Builder::new()
        .name("opal-output monitors".into())
        .spawn(move || {
            loop {
                std::thread::sleep(MONITOR_CHECK_INTERVAL);
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                if !shared.running.load(Ordering::Acquire) {
                    return;
                }
                let any = shared
                    .registry()
                    .outputs
                    .values()
                    .any(|entry| entry.target.is_some() && !entry.closing);
                if any {
                    let _ = wgpu_bridge::run_on_event_loop(move |event_loop| {
                        check_monitors(&shared, event_loop);
                    });
                }
            }
        });
    if let Err(error) = spawned {
        eprintln!("[opal-output] cannot watch for monitor changes: {error}");
    }
}

/// Drives every output. Cheap to clone and safe to use from any thread: the
/// core's actor, the interface, MCP and tests can all hold one.
///
/// Its methods never wait for the event loop, so they are safe to call from
/// the event loop's own thread too. The one exception is
/// [`OutputSystem::screenshot_png`], which waits for a render thread (never
/// for the event loop).
#[derive(Clone)]
pub struct OutputSystem {
    shared: Arc<Shared>,
}

impl OutputSystem {
    /// Creates the output system on the shared GPU. Slides are drawn with
    /// vello's GPU pipeline and cached per output size.
    pub fn new(gpu: Gpu) -> Result<Self, OutputError> {
        let renderer = SlideRenderer::new(&gpu, Pipeline::Gpu)
            .map_err(|error| OutputError::Render(error.to_string()))?;
        let shared = Arc::new(Shared {
            cache: Arc::new(SlideCache::new(renderer, opal_render::cache::OUTPUT_BUDGET)),
            gpu,
            running: Arc::new(AtomicBool::new(true)),
            next_id: AtomicU32::new(1),
            registry: Mutex::new(Registry::default()),
            events: Mutex::new(Vec::new()),
            page_uploads: Mutex::new(None),
        });
        spawn_monitor_watch(Arc::downgrade(&shared));
        Ok(Self { shared })
    }

    /// The hooks to pass to `opal_ui::wgpu_bridge::install_backend`. They
    /// create output windows, route their events, and run the submission
    /// gate around Slint's own GPU work. `on_event` is called on the event
    /// loop's thread.
    pub fn bridge_hooks(
        &self,
        on_event: impl FnMut(OutputId, OutputEvent) + 'static,
    ) -> impl ExtraWindows + 'static {
        OutputHooks {
            shared: self.shared.clone(),
            gate: MainGate::Open,
            on_event: Box::new(on_event),
            events: Vec::new(),
            recheck: false,
            pointers: HashMap::new(),
        }
    }

    /// The GPU context the outputs render with.
    #[must_use]
    pub fn gpu(&self) -> &Gpu {
        &self.shared.gpu
    }

    /// The monitors seen when the event loop last started or opened an
    /// output. Empty until the event loop has started.
    #[must_use]
    pub fn monitors(&self) -> Vec<MonitorInfo> {
        if let Some(fake) = fake_monitors() {
            return fake.clone();
        }
        self.shared.registry().monitors.clone()
    }

    /// Asks the event loop to look at the monitors again. The result shows
    /// in [`Self::monitors`] shortly after.
    pub fn refresh_monitors(&self) {
        let shared = self.shared.clone();
        let _ = wgpu_bridge::run_on_event_loop(move |event_loop| {
            shared.registry().monitors = enumerate_monitors(event_loop);
        });
    }

    /// Looks at the monitors on the event loop and returns them, waiting up
    /// to `timeout`; returns [`Self::monitors`] if the event loop does not
    /// answer in time (or is not running). Do not call it on the event
    /// loop's own thread: it would always time out.
    #[must_use]
    pub fn monitors_now(&self, timeout: Duration) -> Vec<MonitorInfo> {
        if let Some(fake) = fake_monitors() {
            return fake.clone();
        }
        let (reply, answer) = mpsc::channel();
        let shared = self.shared.clone();
        let asked = wgpu_bridge::run_on_event_loop(move |event_loop| {
            let monitors = enumerate_monitors(event_loop);
            shared.registry().monitors.clone_from(&monitors);
            let _ = reply.send(monitors);
        });
        match asked {
            Ok(()) => answer
                .recv_timeout(timeout)
                .unwrap_or_else(|_| self.monitors()),
            Err(_) => self.monitors(),
        }
    }

    /// Opens an output. Returns at once; the window is created on the event
    /// loop, and [`OutputEvent::Opened`] or [`OutputEvent::Failed`] follows.
    /// Commands sent before then are kept and applied when it opens.
    #[must_use]
    pub fn open(&self, config: OutputConfig) -> OutputId {
        let id = OutputId(self.shared.next_id.fetch_add(1, Ordering::Relaxed));
        let stream = match &config.placement {
            Placement::Stream(stream) => Some(stream.clone()),
            _ => None,
        };
        self.shared
            .registry()
            .outputs
            .insert(id, Entry::new(config));
        // A stream has no window: it starts here, without the event loop.
        if let Some(stream) = stream {
            let result = open_stream(&self.shared, id, &stream);
            let mut registry = self.shared.registry();
            if let Some(entry) = registry.outputs.get_mut(&id) {
                match result {
                    Ok(thread) => {
                        entry.thread = Some(thread);
                        entry.status = OutputStatus::Open { size: stream.size };
                        drop(registry);
                        self.shared
                            .emit(id, OutputEvent::Opened { size: stream.size });
                    }
                    Err(error) => {
                        eprintln!("[opal-output] {id}: {error}");
                        entry.status = OutputStatus::Failed(error.clone());
                        entry.closing = true;
                        drop(registry);
                        self.shared.emit(id, OutputEvent::Failed(error));
                    }
                }
            }
        }
        // Wake the event loop. The window is created in
        // `OutputHooks::about_to_wait` (or `resumed`, if the loop has not
        // started), where the hooks know whether this thread holds the
        // submission gate; creating it inside this callback could configure
        // a surface while Slint's rendering holds the gate, and deadlock.
        let _ = wgpu_bridge::run_on_event_loop(|_| {});
        id
    }

    /// Closes an output. Its render thread stops, and the window closes on
    /// the event loop shortly after ([`OutputEvent::Closed`]).
    pub fn close(&self, id: OutputId) {
        let mut registry = self.shared.registry();
        if let Some(entry) = registry.outputs.get_mut(&id) {
            entry.closing = true;
            entry.status = OutputStatus::Closed;
            let _ = entry.commands.send(Command::Close);
        }
    }

    /// The ids of every output that is open or opening.
    #[must_use]
    pub fn outputs(&self) -> Vec<OutputId> {
        let mut ids: Vec<_> = self
            .shared
            .registry()
            .outputs
            .iter()
            .filter(|(_, entry)| !entry.closing)
            .map(|(id, _)| *id)
            .collect();
        ids.sort();
        ids
    }

    /// The outputs whose windows are on screen (not stepped aside or
    /// waiting for their monitor), with whether each has the keyboard, for
    /// a Window menu. Call on the event loop's thread.
    #[must_use]
    pub fn shown_windows(&self) -> Vec<(OutputId, bool)> {
        let registry = self.shared.registry();
        let mut shown: Vec<_> = registry
            .outputs
            .iter()
            .filter(|(_, entry)| !entry.closing && !entry.hidden && !entry.monitor_lost)
            .filter_map(|(id, entry)| Some((*id, entry.window.as_ref()?.has_focus())))
            .collect();
        shown.sort_by_key(|(id, _)| *id);
        shown
    }

    /// Brings output `id`'s window to the front and gives it the keyboard.
    /// Call on the event loop's thread.
    pub fn bring_to_front(&self, id: OutputId) {
        let window = self
            .shared
            .registry()
            .outputs
            .get(&id)
            .and_then(|entry| entry.window.clone());
        if let Some(window) = window {
            window.set_minimized(false);
            window.focus_window();
        }
    }

    /// Where an output is in its life.
    #[must_use]
    pub fn status(&self, id: OutputId) -> Option<OutputStatus> {
        self.shared
            .registry()
            .outputs
            .get(&id)
            .map(|entry| entry.status.clone())
    }

    /// Whether the output covers a screen (or part of one), as against
    /// sitting in an ordinary window that other windows may overlap. An
    /// output on the main window's screen sits in a window.
    #[must_use]
    pub fn covers_screen(&self, id: OutputId) -> bool {
        self.shared
            .registry()
            .outputs
            .get(&id)
            .is_some_and(|entry| entry.target.is_some() && !entry.windowed)
    }

    /// The screens live audience output covers, and the others, in the
    /// pointer's space, for the pointer guard. An output in an ordinary
    /// window, on a screen that is gone or stepped aside for the desktop
    /// covers nothing, and neither does a stage display.
    #[must_use]
    pub fn pointer_screens(&self) -> crate::pointer_guard::Screens {
        let registry = self.shared.registry();
        pointer_screens_of(registry.outputs.values(), &registry.monitors)
    }

    /// Says whether an output shows what the audience sees (the default)
    /// or is a stage display. Only audience outputs keep the pointer off
    /// their screen: the people on stage use theirs, and a screen with no
    /// Opal output on it (running other software) is left alone.
    pub fn set_audience(&self, id: OutputId, audience: bool) {
        if let Some(entry) = self.shared.registry().outputs.get_mut(&id) {
            entry.audience = audience;
        }
    }

    /// A copy of an output's frame timing so far.
    #[must_use]
    pub fn stats(&self, id: OutputId) -> Option<FrameStats> {
        let stats = self.shared.registry().outputs.get(&id)?.stats.clone();
        let stats = stats.lock().unwrap_or_else(PoisonError::into_inner).clone();
        Some(stats)
    }

    fn send(&self, id: OutputId, command: Command) -> Result<(), OutputError> {
        let registry = self.shared.registry();
        let entry = registry
            .outputs
            .get(&id)
            .filter(|entry| !entry.closing)
            .ok_or(OutputError::NoSuchOutput(id))?;
        entry
            .commands
            .send(command)
            .map_err(|_| OutputError::Closed)
    }

    /// Cross-fades the output to `slide`, or to no slide with `None`.
    pub fn show_slide(&self, id: OutputId, slide: Option<Slide>) -> Result<(), OutputError> {
        self.send(id, Command::Show(slide.map(Arc::new)))
    }

    /// Like [`Self::show_slide`], sharing an existing slide.
    pub fn show_shared_slide(
        &self,
        id: OutputId,
        slide: Option<Arc<Slide>>,
    ) -> Result<(), OutputError> {
        self.send(id, Command::Show(slide))
    }

    /// Shows `slide` at once, without a transition (a clock or countdown
    /// moving on a second).
    pub fn replace_slide(
        &self,
        id: OutputId,
        slide: Option<Arc<Slide>>,
    ) -> Result<(), OutputError> {
        self.send(id, Command::Replace(slide))
    }

    /// Shows `overlay` over everything on the output, blanking included (an
    /// alert), fading in; `None` fades it out.
    pub fn show_overlay(
        &self,
        id: OutputId,
        overlay: Option<Arc<opal_render::Overlay>>,
    ) -> Result<(), OutputError> {
        self.send(id, Command::Overlay(overlay))
    }

    /// Fades the output to black (`true`) or back (`false`). The slide and
    /// video carry on underneath.
    pub fn blank(&self, id: OutputId, blank: bool) -> Result<(), OutputError> {
        self.send(id, Command::Blank(blank))
    }

    /// Sets how long cross-fades and blanking take on this output. Zero cuts.
    pub fn set_fade_duration(&self, id: OutputId, fade: Duration) -> Result<(), OutputError> {
        self.send(id, Command::Fade(fade))
    }

    /// Sets how slide changes happen on this output (cut, fade, push and so
    /// on), and how long they and blanking take.
    pub fn set_transition(&self, id: OutputId, transition: Transition) -> Result<(), OutputError> {
        self.send(id, Command::Transition(transition))
    }

    /// Draws the key instead of the picture (white where the slide is,
    /// black elsewhere), for a vision mixer's keyer; or the picture again.
    pub fn set_key(&self, id: OutputId, key: bool) -> Result<(), OutputError> {
        self.send(id, Command::Key(key))
    }

    /// Hides the output's window (`true`), so another app's window on that
    /// screen can be seen, such as a presentation's slide show; or shows
    /// it again. It goes on drawing while hidden.
    pub fn set_hidden(&self, id: OutputId, hidden: bool) {
        let shared = self.shared.clone();
        let _ = wgpu_bridge::run_on_event_loop(move |_| {
            let mut registry = shared.registry();
            let Some(entry) = registry.outputs.get_mut(&id) else {
                return;
            };
            if entry.hidden == hidden {
                return;
            }
            entry.hidden = hidden;
            let window = entry.window.clone().filter(|_| !entry.monitor_lost);
            drop(registry);
            if let Some(window) = window
                && let Err(error) = monitors::set_shown(&window, !hidden)
            {
                eprintln!("[opal-output] {id}: {error}");
            }
        });
    }

    /// How solid the output's window is, from 0 (unseen, though on the
    /// screen) to 1, as it usually is. Nothing elsewhere than macOS.
    pub fn set_alpha(&self, id: OutputId, alpha: f64) {
        let shared = self.shared.clone();
        let _ = wgpu_bridge::run_on_event_loop(move |_| {
            let window = shared
                .registry()
                .outputs
                .get(&id)
                .and_then(|entry| entry.window.clone());
            #[cfg(target_os = "macos")]
            if let Some(window) = window
                && let Err(error) = crate::macos::set_alpha(&window, alpha)
            {
                eprintln!("[opal-output] {id}: {error}");
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (window, alpha);
        });
    }

    /// Where the output's window is on the desktop (see
    /// `macos::desktop_rect`), when it covers a screen and has stepped
    /// aside: what a still of that screen would capture. Answers on the
    /// returned channel, from the event loop; `None` elsewhere than macOS.
    #[must_use]
    pub fn aside_rect(&self, id: OutputId) -> Receiver<Option<(f64, f64, f64, f64)>> {
        let (reply, answer) = mpsc::channel();
        let shared = self.shared.clone();
        let _ = wgpu_bridge::run_on_event_loop(move |_| {
            let registry = shared.registry();
            let window = registry
                .outputs
                .get(&id)
                .filter(|entry| entry.hidden && entry.target.is_some() && !entry.monitor_lost)
                .and_then(|entry| entry.window.clone());
            drop(registry);
            #[cfg(target_os = "macos")]
            let rect = window.and_then(|window| crate::macos::desktop_rect(&window).ok());
            #[cfg(not(target_os = "macos"))]
            let rect = window.and(None);
            let _ = reply.send(rect);
        });
        answer
    }

    /// Where the output's window draws on the desktop, in physical
    /// pixels: left, top, width and height. Answers on the returned
    /// channel, from the event loop; `None` without a window, or while its
    /// monitor is disconnected.
    #[must_use]
    pub fn window_frame(&self, id: OutputId) -> Receiver<Option<(i32, i32, u32, u32)>> {
        let (reply, answer) = mpsc::channel();
        let shared = self.shared.clone();
        let _ = wgpu_bridge::run_on_event_loop(move |_| {
            let registry = shared.registry();
            let window = registry
                .outputs
                .get(&id)
                .filter(|entry| !entry.monitor_lost)
                .and_then(|entry| entry.window.clone());
            drop(registry);
            let frame = window.and_then(|window| {
                let position = window.inner_position().ok()?;
                let size = window.inner_size();
                Some((position.x, position.y, size.width, size.height))
            });
            let _ = reply.send(frame);
        });
        answer
    }

    /// Answers on the returned channel once the event loop has done
    /// everything asked of it before this, such as showing a window.
    #[must_use]
    pub fn after_event_loop(&self) -> Receiver<()> {
        let (reply, answer) = mpsc::channel();
        let _ = wgpu_bridge::run_on_event_loop(move |_| {
            let _ = reply.send(());
        });
        answer
    }

    /// Lays `page` over the output's slides, or takes the page away
    /// (`None`). A page that is not `visible` stays loaded but out of
    /// sight, as while the output is blanked.
    pub fn show_web(&self, id: OutputId, page: Option<opal_web::WebPage>, visible: bool) {
        let wanted = page.map(|page| (page, visible));
        {
            let mut registry = self.shared.registry();
            let Some(entry) = registry.outputs.get_mut(&id) else {
                return;
            };
            if entry.web == wanted {
                return;
            }
            if entry.web.as_ref().map(|(page, _)| &page.url)
                != wanted.as_ref().map(|(page, _)| &page.url)
            {
                entry.page_progress = None;
            }
            entry.web.clone_from(&wanted);
            // Straight to the render thread, ahead of the slide that comes
            // with the page or after it, so Live never shows a slide over
            // the wrong picture.
            let pictures = match (&wanted, &entry.page_pictures) {
                (Some(_), None) => {
                    let frames = Arc::new(VideoFrames::new(&self.shared.gpu));
                    // The pictures are the window's own shape.
                    frames.set_placement(opal_model::media::VideoPlacement {
                        fit: opal_model::media::VideoFit::Stretch,
                        ..Default::default()
                    });
                    entry.page_pictures = Some(frames.clone());
                    Some(Some(frames))
                }
                (None, Some(_)) => {
                    entry.page_pictures = None;
                    Some(None)
                }
                _ => None,
            };
            if let Some(pictures) = pictures {
                let _ = entry.commands.send(Command::Page(pictures));
            }
        }
        if wanted.is_some() {
            start_page_uploads(&self.shared);
        }
        let shared = self.shared.clone();
        let _ = wgpu_bridge::run_on_event_loop(move |_| apply_web(&shared, id));
    }

    /// Does `media` to the video on every web page shown over an output
    /// (only the live item's page is shown).
    pub fn control_web(&self, media: opal_web::PageMedia) {
        let _ = wgpu_bridge::run_on_event_loop(move |_| {
            WEB_PAGES.with_borrow(|pages| {
                for page in pages.0.values() {
                    page.control(media);
                }
            });
        });
    }

    /// Where the video on a web page shown over an output has got, from
    /// the last few times it was asked (a few times a second while a page
    /// is shown). `None` without a page, or when its page has no video.
    #[must_use]
    pub fn page_progress(&self) -> Option<opal_web::PageProgress> {
        self.shared
            .registry()
            .outputs
            .values()
            .filter(|entry| entry.web.is_some() && !entry.closing)
            .filter_map(|entry| entry.page_progress)
            .filter(|(_, asked)| asked.elapsed() < PAGE_PROGRESS_FRESH)
            .max_by_key(|(_, asked)| *asked)
            .map(|(progress, _)| progress)
    }

    /// Shows the latest frame of `video` behind the slides, or no video.
    pub fn set_video(
        &self,
        id: OutputId,
        video: Option<Arc<VideoFrames>>,
    ) -> Result<(), OutputError> {
        self.send(id, Command::Video(video))
    }

    /// Plays `beneath` under the output's video, each in its place, the
    /// first at the bottom: the other videos of a slide with several.
    pub fn set_videos_beneath(
        &self,
        id: OutputId,
        beneath: Vec<Arc<VideoFrames>>,
    ) -> Result<(), OutputError> {
        self.send(id, Command::Beneath(beneath))
    }

    /// Also draws every frame of the output into `texture`, so the operator
    /// window can show what the audience sees without a copy (`None` stops).
    /// Make it with [`preview_texture`] at the output's aspect ratio, and
    /// make a new one when the output is resized. `frames` counts the
    /// frames that change it (see [`PreviewFrames`]): redraw the operator
    /// window whenever the count moves.
    pub fn set_preview(
        &self,
        id: OutputId,
        preview: Option<(wgpu::Texture, crate::PreviewFrames)>,
    ) -> Result<(), OutputError> {
        self.send(id, Command::Preview(preview))
    }

    /// Asks for a copy of the output's next frame. The answer arrives on the
    /// returned channel, so this never blocks.
    pub fn request_screenshot(
        &self,
        id: OutputId,
    ) -> Result<Receiver<Result<RgbaImage, OutputError>>, OutputError> {
        let (reply, answer) = mpsc::channel();
        self.send(id, Command::Screenshot(reply))?;
        Ok(answer)
    }

    /// The output's next frame as PNG bytes, at the output's full size.
    ///
    /// Waits up to `timeout` for the render thread, never for the event
    /// loop. Calling it on the event loop's thread is allowed but not ideal:
    /// if Slint is reconfiguring a window at that moment, the render thread
    /// waits for the event loop, and this times out.
    pub fn screenshot_png(&self, id: OutputId, timeout: Duration) -> Result<Vec<u8>, OutputError> {
        let image = self
            .request_screenshot(id)?
            .recv_timeout(timeout)
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => OutputError::Timeout,
                mpsc::RecvTimeoutError::Disconnected => OutputError::Closed,
            })??;
        image
            .to_png()
            .map_err(|error| OutputError::Render(error.to_string()))
    }

    /// Stops every render thread and closes every window. Call on the event
    /// loop's thread after the event loop has returned. Never deadlocks: the
    /// submission gate is forced open first, so no render thread can be left
    /// waiting for the event loop, and a thread that hasn't stopped by
    /// [`SHUTDOWN_WAIT`] (one stuck presenting a frame, or in a video
    /// player) is left behind with its window, for the process's exit to
    /// end. Returns whether every thread stopped.
    #[must_use = "a thread left behind may need saying so"]
    pub fn shutdown(&self) -> bool {
        self.shared.running.store(false, Ordering::Release);
        self.shared.gpu.gate.force_open();
        let entries: Vec<Entry> = {
            let mut registry = self.shared.registry();
            registry.by_window.clear();
            registry.outputs.drain().map(|(_, entry)| entry).collect()
        };
        for entry in &entries {
            let _ = entry.commands.send(Command::Close);
        }
        let deadline = std::time::Instant::now() + SHUTDOWN_WAIT;
        let mut stopped = true;
        let mut windows = Vec::new();
        for mut entry in entries {
            let Some(thread) = entry.thread.take() else {
                windows.extend(entry.window.take());
                continue;
            };
            if finishes_by(&thread, deadline) {
                let _ = thread.join();
                windows.extend(entry.window.take());
            } else {
                // Still drawing into its window: both are left alone.
                stopped = false;
                std::mem::forget(entry);
                std::mem::forget(thread);
            }
        }
        // Windows are dropped here, on the main thread, after their surfaces.
        drop(windows);
        stopped
    }
}

/// How long [`OutputSystem::shutdown`] waits for the render threads.
pub const SHUTDOWN_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Whether `thread` finishes by `deadline`, checking every few
/// milliseconds.
fn finishes_by(thread: &std::thread::JoinHandle<()>, deadline: std::time::Instant) -> bool {
    while !thread.is_finished() {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    true
}

/// The format of preview textures: one Slint can show (output rule 7)
/// that blends like the outputs (pitfall 8).
pub const PREVIEW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Makes a texture for [`OutputSystem::set_preview`], `width` pixels wide,
/// with the height that gives an output of `output_size` the same shape.
#[must_use]
pub fn preview_texture(gpu: &Gpu, width: u32, output_size: (u32, u32)) -> wgpu::Texture {
    let (out_w, out_h) = (output_size.0.max(1), output_size.1.max(1));
    let width = width.clamp(16, out_w.max(16));
    let height = ((u64::from(width) * u64::from(out_h)) / u64::from(out_w)).max(1) as u32;
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("output preview"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: PREVIEW_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

/// What the event loop's thread holds of the submission gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MainGate {
    Open,
    /// Slint is rendering: others may submit but not reconfigure.
    Entered,
    /// Slint is reconfiguring: nobody else may submit.
    Closed,
}

impl MainGate {
    /// Slint is about to, or may, reconfigure a surface (a window shown,
    /// resized or drawn at a new size): nobody else submits until the
    /// event loop has handled this batch of events. The main thread leaves
    /// first if it is inside, so it never waits for itself.
    fn closed(self, gate: &opal_render::SubmitGate) -> Self {
        match self {
            Self::Closed => {}
            Self::Entered => {
                gate.leave();
                gate.close();
            }
            Self::Open => gate.close(),
        }
        Self::Closed
    }

    /// Slint is about to render: others may submit, but not reconfigure.
    fn entered(self, gate: &opal_render::SubmitGate) -> Self {
        if self == Self::Open {
            gate.enter();
            Self::Entered
        } else {
            self
        }
    }

    /// The batch of events is done: the gate is open again.
    fn opened(self, gate: &opal_render::SubmitGate) -> Self {
        match self {
            Self::Open => {}
            Self::Entered => gate.leave(),
            Self::Closed => gate.open(),
        }
        Self::Open
    }
}

type EventCallback = Box<dyn FnMut(OutputId, OutputEvent)>;

struct OutputHooks {
    shared: Arc<Shared>,
    gate: MainGate,
    on_event: EventCallback,
    /// Events gathered while the registry is locked, delivered afterwards so
    /// the callback may call back into the output system.
    events: Vec<(OutputId, OutputEvent)>,
    /// Whether the main window has moved to another screen since the
    /// outputs' places were last checked.
    recheck: bool,
    /// Where the pointer is over each output in an ordinary window, which
    /// it moves and sizes (see [`frameless`](crate::frameless)).
    pointers: HashMap<WindowId, PhysicalPosition<f64>>,
}

impl OutputHooks {
    /// An output in an ordinary window has no frame: dragging it anywhere
    /// moves it, and dragging its edges sizes it, with the pointer's shape
    /// saying which.
    fn move_or_size(&mut self, window: &Window, event: &WindowEvent) {
        let id = window.id();
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.pointers.insert(id, *position);
                let edge =
                    crate::frameless::edge(*position, window.inner_size(), window.scale_factor());
                window.set_cursor(crate::frameless::cursor(edge));
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointers.remove(&id);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let edge = self.pointers.get(&id).and_then(|position| {
                    crate::frameless::edge(*position, window.inner_size(), window.scale_factor())
                });
                let started = match edge {
                    Some(direction) => window.drag_resize_window(direction),
                    None => window.drag_window(),
                };
                if let Err(error) = started {
                    eprintln!("[opal-output] couldn't move or size the window: {error}");
                }
            }
            _ => {}
        }
    }

    fn deliver(&mut self) {
        let mut events = std::mem::take(&mut self.events);
        events.append(
            &mut self
                .shared
                .events
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        );
        for (id, event) in events {
            (self.on_event)(id, event);
        }
    }

    /// Lets go of the gate if Slint's rendering holds it, so this thread can
    /// configure a surface without waiting for itself.
    fn release_entered(&mut self) {
        if self.gate == MainGate::Entered {
            self.shared.gpu.gate.leave();
            self.gate = MainGate::Open;
        }
    }

    /// Joins render threads that have finished and drops their windows.
    fn reap_closed(&mut self) {
        let mut finished = Vec::new();
        {
            let mut registry = self.shared.registry();
            let done: Vec<OutputId> = registry
                .outputs
                .iter()
                .filter(|(_, entry)| {
                    entry.closing && entry.thread.as_ref().is_none_or(JoinHandle::is_finished)
                })
                .map(|(id, _)| *id)
                .collect();
            for id in done {
                if let Some(entry) = registry.outputs.remove(&id) {
                    if let Some(window) = &entry.window {
                        registry.by_window.remove(&window.id());
                    }
                    finished.push((id, entry));
                }
            }
        }
        for (id, mut entry) in finished {
            WEB_PAGES.with_borrow_mut(|pages| pages.0.remove(&id));
            if let Some(thread) = entry.thread.take() {
                let _ = thread.join();
            }
            drop(entry);
            self.events.push((id, OutputEvent::Closed));
        }
    }
}

impl ExtraWindows for OutputHooks {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.shared.registry().monitors = enumerate_monitors(event_loop);
        self.release_entered();
        let events = &mut self.events;
        create_pending(&self.shared, event_loop, &mut |id, event| {
            events.push((id, event));
        });
        self.deliver();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: &WindowEvent,
    ) {
        let Some((id, size, framed)) = ({
            let registry = self.shared.registry();
            registry.by_window.get(&window_id).and_then(|id| {
                registry.outputs.get(id).map(|entry| {
                    // In an ordinary window (one that covers no screen), it
                    // has no frame of its own.
                    let windowed = entry.target.is_none() || entry.windowed;
                    let window = entry.window.clone().filter(|_| windowed);
                    (*id, entry.size.clone(), window)
                })
            })
        }) else {
            return;
        };
        if let Some(window) = framed {
            self.move_or_size(&window, event);
        }
        let output_event = match event {
            WindowEvent::Resized(new_size) => {
                size.store(
                    pack_size(new_size.width, new_size.height),
                    Ordering::Release,
                );
                if let Some(entry) = self.shared.registry().outputs.get_mut(&id)
                    && matches!(entry.status, OutputStatus::Open { .. })
                {
                    entry.status = OutputStatus::Open {
                        size: (new_size.width, new_size.height),
                    };
                }
                WEB_PAGES.with_borrow(|pages| {
                    if let Some(page) = pages.0.get(&id) {
                        page.resize((new_size.width, new_size.height));
                    }
                });
                Some(OutputEvent::Resized {
                    size: (new_size.width, new_size.height),
                })
            }
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                key(&event.logical_key).map(OutputEvent::Key)
            }
            WindowEvent::CloseRequested => Some(OutputEvent::CloseRequested),
            _ => None,
        };
        if let Some(output_event) = output_event {
            (self.on_event)(id, output_event);
        }
        // Unplugging a monitor makes macOS move its windows elsewhere, so a
        // move or resize is the first sign an output has lost its monitor.
        if matches!(
            event,
            WindowEvent::Moved(_)
                | WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. }
        ) {
            check_monitors(&self.shared, event_loop);
            self.deliver();
        }
    }

    fn before_slint_surface_change(&mut self) {
        self.gate = self.gate.closed(&self.shared.gpu.gate);
    }

    fn before_slint_render(&mut self) {
        self.gate = self.gate.entered(&self.shared.gpu.gate);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.gate = self.gate.opened(&self.shared.gpu.gate);
        // Outputs opened before the event loop could take a request.
        let events = &mut self.events;
        create_pending(&self.shared, event_loop, &mut |id, event| {
            events.push((id, event));
        });
        self.reap_closed();
        if std::mem::take(&mut self.recheck) {
            check_monitors(&self.shared, event_loop);
        }
        self.deliver();
    }

    fn main_window_screen(&mut self, monitor: Option<&MonitorHandle>) {
        self.shared.registry().main_screen = monitor.cloned();
        self.recheck = true;
    }
}

fn key(key: &Key) -> Option<OutputKey> {
    Some(match key {
        Key::Named(NamedKey::ArrowLeft) => OutputKey::ArrowLeft,
        Key::Named(NamedKey::ArrowRight) => OutputKey::ArrowRight,
        Key::Named(NamedKey::ArrowUp) => OutputKey::ArrowUp,
        Key::Named(NamedKey::ArrowDown) => OutputKey::ArrowDown,
        Key::Named(NamedKey::PageUp) => OutputKey::PageUp,
        Key::Named(NamedKey::PageDown) => OutputKey::PageDown,
        Key::Named(NamedKey::Space) => OutputKey::Space,
        Key::Named(NamedKey::Enter) => OutputKey::Enter,
        Key::Named(NamedKey::Escape) => OutputKey::Escape,
        Key::Character(text) => OutputKey::Character(text.to_lowercase()),
        _ => return None,
    })
}

/// Pretend screens, for checking the interface by screenshot with
/// arrangements this computer doesn't have: `OPAL_FAKE_SCREENS` lists them
/// as `WIDTHxHEIGHT+X+Y` (X and Y may be negative), each with an optional
/// `@SCALE` after the size (pixels per point, as a Retina screen's 2) and
/// an optional `:name`, separated by `;`. The first is the main screen. Windows still
/// open on the real ones.
fn fake_monitors() -> Option<&'static Vec<MonitorInfo>> {
    static FAKE: std::sync::OnceLock<Option<Vec<MonitorInfo>>> = std::sync::OnceLock::new();
    FAKE.get_or_init(|| parse_fake_monitors(&std::env::var("OPAL_FAKE_SCREENS").ok()?))
        .as_ref()
}

fn parse_fake_monitors(text: &str) -> Option<Vec<MonitorInfo>> {
    let mut monitors = Vec::new();
    for (index, entry) in text.split(';').filter(|e| !e.trim().is_empty()).enumerate() {
        let (geometry, name) = match entry.trim().split_once(':') {
            Some((geometry, name)) => (geometry, Some(name.to_owned())),
            None => (entry.trim(), None),
        };
        let (size, place) = geometry.split_once('+')?;
        let (size, scale) = match size.split_once('@') {
            Some((size, scale)) => (size, scale.parse().ok()?),
            None => (size, 1.0),
        };
        let (width, height) = size.split_once('x')?;
        let (x, y) = place.split_once('+')?;
        monitors.push(MonitorInfo {
            index,
            name,
            position: (x.parse().ok()?, y.parse().ok()?),
            size: (width.parse().ok()?, height.parse().ok()?),
            scale_factor: scale,
            refresh_hz: Some(60.0),
            is_primary: index == 0,
        });
    }
    (!monitors.is_empty()).then_some(monitors)
}

fn enumerate_monitors(event_loop: &ActiveEventLoop) -> Vec<MonitorInfo> {
    monitors::list(event_loop)
        .into_iter()
        .map(|(_, info)| info)
        .collect()
}

/// What to do to one output after looking at the monitors.
enum MonitorChange {
    Lost(Arc<Window>),
    /// The monitor is back; the window is shown again unless it is hidden.
    Back(Arc<Window>, usize, bool, monitors::Fit),
    Moved(Arc<Window>, usize),
    /// The main window has moved onto the output's screen, or off it: the
    /// output goes into an ordinary window, or covers its screen again.
    Refit(Arc<Window>, usize, monitors::Fit),
}

/// Puts `window` on `monitor` as `fit` says.
fn apply_fit(window: &Window, monitor: &MonitorHandle, fit: monitors::Fit) -> Result<(), String> {
    match fit {
        monitors::Fit::Cover => monitors::place_on(window, monitor),
        monitors::Fit::Window => monitors::window_on(window, monitor),
    }
}

/// How the output in `entry` should be shown on screen `index`, with the
/// main window on screen `main` of `screens`. Only a whole-screen output
/// gives way to the main window: a region is part of a screen chosen on
/// purpose (and screen numbers from Identify are regions).
fn entry_fit(entry: &Entry, index: usize, main: Option<usize>, screens: usize) -> monitors::Fit {
    if matches!(entry.config.placement, Placement::Monitor(_)) {
        monitors::fit(index, main, screens)
    } else {
        monitors::Fit::Cover
    }
}

/// Hides outputs whose monitor has gone and puts them back when it returns,
/// and keeps outputs off the main window: an output on its screen sits in
/// an ordinary window, and covers its screen again once the main window has
/// moved away. Runs on the event loop's thread; touches windows but not the
/// GPU, so it is safe whatever the submission gate is doing.
fn check_monitors(shared: &Arc<Shared>, event_loop: &ActiveEventLoop) {
    let monitors = monitors::list(event_loop);
    let infos: Vec<MonitorInfo> = monitors.iter().map(|(_, info)| info.clone()).collect();
    let mut changes = Vec::new();
    {
        let mut registry = shared.registry();
        registry.monitors.clone_from(&infos);
        let main = monitors::main_window_screen(registry.main_screen.as_ref(), &monitors);
        for (id, entry) in &mut registry.outputs {
            let (Some(target), Some(window)) = (&entry.target, &entry.window) else {
                continue;
            };
            if entry.closing {
                continue;
            }
            match (monitors::find(target, &infos), entry.monitor_lost) {
                (None, false) => {
                    entry.monitor_lost = true;
                    entry.status = OutputStatus::MonitorLost;
                    changes.push((*id, MonitorChange::Lost(window.clone())));
                }
                (None, true) => {}
                (Some(index), lost) => {
                    let on_target = window.current_monitor().as_ref() == Some(&monitors[index].0);
                    let moved = infos[index].position != target.position;
                    let window = window.clone();
                    entry.target = Some(infos[index].clone());
                    let fit = entry_fit(entry, index, main, infos.len());
                    let windowed = fit == monitors::Fit::Window;
                    let refit = windowed != entry.windowed;
                    entry.windowed = windowed;
                    if lost {
                        entry.monitor_lost = false;
                        let shown = !entry.hidden;
                        changes.push((*id, MonitorChange::Back(window, index, shown, fit)));
                    } else if refit {
                        changes.push((*id, MonitorChange::Refit(window, index, fit)));
                    } else if !windowed && (!on_target || moved) {
                        // An output in a window stays wherever the operator
                        // puts it.
                        changes.push((*id, MonitorChange::Moved(window, index)));
                    }
                }
            }
        }
    }
    for (id, change) in changes {
        let result = match &change {
            MonitorChange::Lost(window) => monitors::set_shown(window, false),
            MonitorChange::Back(window, index, shown, fit) => {
                apply_fit(window, &monitors[*index].0, *fit)
                    .and_then(|()| monitors::set_shown(window, *shown))
            }
            MonitorChange::Moved(window, index) => monitors::place_on(window, &monitors[*index].0),
            MonitorChange::Refit(window, index, fit) => {
                apply_fit(window, &monitors[*index].0, *fit)
            }
        };
        if let Err(error) = result {
            eprintln!("[opal-output] {id}: {error}");
        }
        match change {
            MonitorChange::Lost(_) => shared.emit(id, OutputEvent::MonitorLost),
            MonitorChange::Refit(_, _, fit) => {
                shared.emit(id, OutputEvent::CoversScreen(fit == monitors::Fit::Cover));
            }
            MonitorChange::Back(window, ..) => {
                let size = window.inner_size();
                if let Some(entry) = shared.registry().outputs.get_mut(&id) {
                    entry.status = OutputStatus::Open {
                        size: (size.width, size.height),
                    };
                }
                shared.emit(id, OutputEvent::MonitorRestored);
            }
            MonitorChange::Moved(..) => {}
        }
    }
}

/// The web pages over output windows, by output.
#[derive(Default)]
struct WebPagesByOutput(HashMap<OutputId, opal_web::WebPages>);

#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(clippy::forget_non_drop, reason = "pages hold nothing on this system")
)]
impl Drop for WebPagesByOutput {
    /// Only when the window thread ends, as Opal quits. A web view needs
    /// the web view library's own thread-local state to close, which is
    /// gone by then, so the pages are left for the system to clear up.
    fn drop(&mut self) {
        for (_, pages) in self.0.drain() {
            std::mem::forget(pages);
        }
    }
}

thread_local! {
    /// The web pages over output windows. Web views belong to the window
    /// thread, so they are kept here rather than in the registry.
    static WEB_PAGES: std::cell::RefCell<WebPagesByOutput> =
        std::cell::RefCell::new(WebPagesByOutput::default());
}

/// How often a web page shown over an output is pictured for Live: about
/// 20 times a second, which `WebKit` keeps up with at Live's size.
const PAGE_PICTURE_PERIOD: Duration = Duration::from_millis(50);

/// How wide pictures of a web page are, in pixels: enough for Live and the
/// operator's screenshots.
const PAGE_PICTURE_WIDTH: u32 = 960;

/// How many picture rounds go by between asking where a page's video has
/// got: four times a second.
const PAGE_PROGRESS_EVERY: u32 = 5;

/// How long an answer about a page's video stands.
const PAGE_PROGRESS_FRESH: Duration = Duration::from_secs(2);

/// A picture of a web page, for the output whose pictures these are.
type PageUpload = (Arc<VideoFrames>, opal_web::Snapshot);

/// Starts the thread that pictures web pages for Live, unless it runs.
///
/// Every [`PAGE_PICTURE_PERIOD`] it asks the event loop to picture each
/// page shown (see [`pump_page_pictures`]), and it uploads the pictures as
/// they come, off the window thread. It stops once no page is shown.
fn start_page_uploads(shared: &Arc<Shared>) {
    let mut uploads = shared
        .page_uploads
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if uploads.is_some() {
        return;
    }
    let (sender, receiver) = mpsc::channel::<PageUpload>();
    let weak = Arc::downgrade(shared);
    let spawned = std::thread::Builder::new()
        .name("opal-output web pictures".into())
        .spawn(move || {
            let mut asked = std::time::Instant::now();
            loop {
                match receiver.recv_timeout(PAGE_PICTURE_PERIOD) {
                    Ok((frames, snapshot)) => frames.upload_still(&RgbaImage {
                        width: snapshot.width,
                        height: snapshot.height,
                        pixels: snapshot.pixels,
                    }),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
                if asked.elapsed() < PAGE_PICTURE_PERIOD {
                    continue;
                }
                asked = std::time::Instant::now();
                let Some(shared) = weak.upgrade() else {
                    return;
                };
                {
                    // Under the lock `start_page_uploads` takes, so a page
                    // shown meanwhile either is seen here or starts anew.
                    let mut uploads = shared
                        .page_uploads
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    let any = shared.running.load(Ordering::Acquire)
                        && shared
                            .registry()
                            .outputs
                            .values()
                            .any(|entry| entry.page_pictures.is_some() && !entry.closing);
                    if !any {
                        *uploads = None;
                        return;
                    }
                }
                let _ = wgpu_bridge::run_on_event_loop(move |_| pump_page_pictures(&shared));
            }
        });
    match spawned {
        Ok(_) => *uploads = Some(sender),
        Err(error) => eprintln!("[opal-output] can't picture web pages for Live: {error}"),
    }
}

/// How long a picture of a page may take before it is given up on.
/// `WebKit` now and then never answers, and Live would stop.
const PAGE_PICTURE_LIMIT: Duration = Duration::from_secs(1);

thread_local! {
    /// The outputs whose page is being pictured now, with when it was
    /// asked and a number for the request, so a picture is never asked for
    /// twice and one that never comes is given up on.
    static PICTURING: std::cell::RefCell<HashMap<OutputId, (std::time::Instant, u64)>> =
        std::cell::RefCell::default();
    /// The number for the next request.
    static PICTURE_NUMBER: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Asks each web page shown in sight for a picture, unless one is on its
/// way, and sends it to be uploaded; and now and then asks every page
/// shown where its video has got. Runs on the event loop's thread.
fn pump_page_pictures(shared: &Arc<Shared>) {
    thread_local! {
        static ROUNDS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    let round = ROUNDS.get().wrapping_add(1);
    ROUNDS.set(round);
    if round.is_multiple_of(PAGE_PROGRESS_EVERY) {
        ask_page_progress(shared);
    }
    let Some(sender) = shared
        .page_uploads
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
    else {
        return;
    };
    let wanted: Vec<(OutputId, Arc<VideoFrames>)> = shared
        .registry()
        .outputs
        .iter()
        .filter(|(_, entry)| !entry.closing && entry.web.as_ref().is_some_and(|(_, seen)| *seen))
        .filter_map(|(id, entry)| Some((*id, entry.page_pictures.clone()?)))
        .collect();
    WEB_PAGES.with_borrow(|pages| {
        for (id, frames) in wanted {
            let Some(page) = pages.0.get(&id) else {
                continue;
            };
            let now = std::time::Instant::now();
            let waiting = PICTURING.with_borrow(|busy| {
                busy.get(&id)
                    .is_some_and(|(asked, _)| now.duration_since(*asked) < PAGE_PICTURE_LIMIT)
            });
            if waiting {
                continue;
            }
            let number = PICTURE_NUMBER.get().wrapping_add(1);
            PICTURE_NUMBER.set(number);
            PICTURING.with_borrow_mut(|busy| busy.insert(id, (now, number)));
            // Only this request's answer clears it: a late answer to one
            // given up on leaves the newer request waiting.
            let done = move || {
                PICTURING.with_borrow_mut(|busy| {
                    if busy.get(&id).is_some_and(|(_, current)| *current == number) {
                        busy.remove(&id);
                    }
                });
            };
            let sender = sender.clone();
            let asked = page.snapshot(PAGE_PICTURE_WIDTH, move |snapshot| {
                done();
                if let Some(snapshot) = snapshot {
                    let _ = sender.send((frames, snapshot));
                }
            });
            if !asked {
                done();
            }
        }
    });
}

/// Asks every web page shown where its video has got, and keeps the answer
/// with its output. Runs on the event loop's thread.
fn ask_page_progress(shared: &Arc<Shared>) {
    let shown: Vec<OutputId> = shared
        .registry()
        .outputs
        .iter()
        .filter(|(_, entry)| entry.web.is_some() && !entry.closing)
        .map(|(id, _)| *id)
        .collect();
    WEB_PAGES.with_borrow(|pages| {
        for id in shown {
            let Some(page) = pages.0.get(&id) else {
                continue;
            };
            let weak = Arc::downgrade(shared);
            let url = page.page().map(|page| page.url.clone());
            page.progress(move |progress| {
                let Some(shared) = weak.upgrade() else {
                    return;
                };
                let mut registry = shared.registry();
                // Only for the page it was asked of.
                if let Some(entry) = registry.outputs.get_mut(&id)
                    && entry.web.as_ref().map(|(page, _)| &page.url) == url.as_ref()
                {
                    entry.page_progress =
                        progress.map(|progress| (progress, std::time::Instant::now()));
                }
            });
        }
    });
}

/// Shows the web page the output should have. Runs on the event loop's
/// thread.
fn apply_web(shared: &Shared, id: OutputId) {
    let (window, wanted, size) = {
        let registry = shared.registry();
        let Some(entry) = registry.outputs.get(&id) else {
            return;
        };
        let size = entry.window.as_ref().map(|window| window.inner_size());
        (entry.window.clone(), entry.web.clone(), size)
    };
    let (Some(window), Some(size)) = (window, size) else {
        // Applied when the window is made.
        return;
    };
    WEB_PAGES.with_borrow_mut(|pages| {
        let shown = pages.0.entry(id).or_default().show(
            &*window,
            (size.width, size.height),
            wanted.as_ref().map(|(page, _)| page),
            wanted.as_ref().is_some_and(|(_, visible)| *visible),
        );
        if let Err(error) = shown {
            eprintln!("[opal-output] {id}: can't show the web page: {error}");
        }
        if wanted.is_none() {
            pages.0.remove(&id);
        }
    });
}

/// Creates windows for every output still waiting for one. Runs on the
/// event loop's thread, never while that thread is inside the gate.
fn create_pending(
    shared: &Arc<Shared>,
    event_loop: &ActiveEventLoop,
    emit: &mut dyn FnMut(OutputId, OutputEvent),
) {
    let pending: Vec<(OutputId, OutputConfig, Receiver<Command>)> = {
        let mut registry = shared.registry();
        let mut pending: Vec<_> = registry
            .outputs
            .iter_mut()
            .filter(|(_, entry)| !entry.closing)
            .filter_map(|(id, entry)| {
                entry
                    .receiver
                    .take()
                    .map(|receiver| (*id, entry.config.clone(), receiver))
            })
            .collect();
        pending.sort_by_key(|(id, _, _)| *id);
        pending
    };
    if pending.is_empty() {
        return;
    }
    let listed = monitors::list(event_loop);
    let main = {
        let mut registry = shared.registry();
        registry.monitors = listed.iter().map(|(_, info)| info.clone()).collect();
        monitors::main_window_screen(registry.main_screen.as_ref(), &listed)
    };
    for (id, config, receiver) in pending {
        // An output never covers the main window (see `monitors::fit`).
        let fit = match config.placement {
            Placement::Monitor(index) => monitors::fit(index, main, listed.len()),
            _ => monitors::Fit::Cover,
        };
        let result = create_output(shared, event_loop, id, &config, fit, receiver);
        let mut registry = shared.registry();
        let Some(entry) = registry.outputs.get_mut(&id) else {
            continue;
        };
        match result {
            Ok(Created {
                window,
                thread,
                size,
                target,
            }) => {
                let window_id = window.id();
                if entry.hidden
                    && let Err(error) = monitors::set_shown(&window, false)
                {
                    eprintln!("[opal-output] {id}: {error}");
                }
                entry.window = Some(window);
                entry.windowed = target.is_some() && fit == monitors::Fit::Window;
                entry.target = target;
                entry.thread = Some(thread);
                entry.status = OutputStatus::Open { size };
                registry.by_window.insert(window_id, id);
                let web = registry.outputs.get(&id).is_some_and(|e| e.web.is_some());
                drop(registry);
                if web {
                    apply_web(shared, id);
                }
                emit(id, OutputEvent::Opened { size });
            }
            Err(error) => {
                eprintln!("[opal-output] {id}: {error}");
                entry.status = OutputStatus::Failed(error.clone());
                entry.closing = true;
                drop(registry);
                emit(id, OutputEvent::Failed(error));
            }
        }
    }
}

/// Starts the render thread of a windowless output, which draws `stream`'s
/// frames at its rate and hands them to its sink.
fn open_stream(
    shared: &Arc<Shared>,
    id: OutputId,
    stream: &crate::types::StreamConfig,
) -> Result<JoinHandle<()>, OutputError> {
    let (width, height) = (stream.size.0.max(1), stream.size.1.max(1));
    let (numerator, denominator) = stream.frame_rate;
    if numerator == 0 || denominator == 0 {
        return Err(OutputError::Render("a stream needs a frame rate".into()));
    }
    let rate = f64::from(numerator) / f64::from(denominator);
    let (receiver, size, stats) = {
        let mut registry = shared.registry();
        let entry = registry
            .outputs
            .get_mut(&id)
            .ok_or(OutputError::NoSuchOutput(id))?;
        let receiver = entry.receiver.take().ok_or(OutputError::NoSuchOutput(id))?;
        (receiver, entry.size.clone(), entry.stats.clone())
    };
    size.store(pack_size(width, height), Ordering::Release);
    {
        let mut stats = stats.lock().unwrap_or_else(PoisonError::into_inner);
        stats.size = (width, height);
        stats.refresh_hz = rate;
    }
    // Only the size and format matter without a surface: frames are drawn
    // in the format they are read back in.
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: opal_render::READBACK_FORMAT,
        width,
        height,
        present_mode: wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: 2,
        alpha_mode: wgpu::CompositeAlphaMode::Auto,
        view_formats: vec![],
        color_space: wgpu::SurfaceColorSpace::Auto,
    };
    render_thread::spawn(OutputRenderer {
        name: id.0.to_string(),
        gpu: shared.gpu.clone(),
        cache: shared.cache.clone(),
        surface: None,
        config,
        stream: Some(render_thread::StreamOut {
            sink: stream.sink.clone(),
            period: Duration::from_secs_f64(1.0 / rate),
            alpha: stream.alpha,
        }),
        refresh_hz: rate,
        pending_size: size,
        stats,
        commands: receiver,
        running: shared.running.clone(),
        first_frame: None,
    })
    .map_err(|error| OutputError::Window(error.to_string()))
}

/// A created output.
struct Created {
    window: Arc<Window>,
    thread: JoinHandle<()>,
    /// Size in physical pixels.
    size: (u32, u32),
    /// The monitor it covers, if any.
    target: Option<MonitorInfo>,
}

/// Creates the window for `config` on the event loop. Returns the monitor it
/// was placed on, if any: an output for a whole monitor covers it, unless
/// `fit` puts it in an ordinary window there (the main window's screen).
fn create_window(
    event_loop: &ActiveEventLoop,
    id: OutputId,
    config: &OutputConfig,
    fit: monitors::Fit,
) -> Result<(Arc<Window>, Option<MonitorHandle>), OutputError> {
    let mut attributes = Window::default_attributes().with_title(config.title.clone());
    let mut covers_monitor = None;
    let mut covers_part: Option<(f64, f64, f64, f64)> = None;
    let mut raise = true;
    let mut frameless_window = false;
    match &config.placement {
        Placement::Monitor(index) if fit == monitors::Fit::Window => {
            let monitor = event_loop
                .available_monitors()
                .nth(*index)
                .ok_or(OutputError::MonitorNotFound(*index))?;
            let (position, size) = monitors::window_frame(&monitor);
            attributes = attributes
                .with_position(position)
                .with_inner_size(size)
                .with_decorations(false);
            frameless_window = true;
            raise = false;
            covers_monitor = Some(monitor);
        }
        Placement::Monitor(index) => {
            let monitor = event_loop
                .available_monitors()
                .nth(*index)
                .ok_or(OutputError::MonitorNotFound(*index))?;
            attributes = attributes.with_decorations(false).with_resizable(false);
            if cfg!(target_os = "macos") {
                // A plain window placed on the monitor; `macos::cover_screen`
                // then raises it and sizes it to the screen exactly. winit
                // reports positions in physical pixels of that monitor;
                // AppKit wants points.
                let scale = monitor.scale_factor();
                let position = monitor.position().to_logical::<f64>(scale);
                let size = monitor.size().to_logical::<f64>(scale);
                attributes = attributes
                    .with_position(LogicalPosition::new(position.x, position.y))
                    .with_inner_size(LogicalSize::new(size.width, size.height));
            } else {
                attributes = attributes.with_fullscreen(Some(
                    opal_ui::wgpu_bridge::winit::window::Fullscreen::Borderless(Some(
                        monitor.clone(),
                    )),
                ));
            }
            covers_monitor = Some(monitor);
        }
        Placement::Region {
            monitor: index,
            area,
        } => {
            let monitor = event_loop
                .available_monitors()
                .nth(*index)
                .ok_or(OutputError::MonitorNotFound(*index))?;
            let scale = monitor.scale_factor();
            let position = monitor.position().to_logical::<f64>(scale);
            let size = monitor.size().to_logical::<f64>(scale);
            let (x, y, width, height) = *area;
            attributes = attributes
                .with_decorations(false)
                .with_resizable(false)
                .with_window_level(opal_ui::wgpu_bridge::winit::window::WindowLevel::AlwaysOnTop)
                .with_position(LogicalPosition::new(
                    position.x + x * size.width,
                    position.y + y * size.height,
                ))
                .with_inner_size(LogicalSize::new(width * size.width, height * size.height));
            covers_part = Some(*area);
            covers_monitor = Some(monitor);
        }
        Placement::Stream(_) => {
            return Err(OutputError::Window("a stream has no window".into()));
        }
        Placement::Window { size, position } => {
            attributes = attributes
                .with_inner_size(LogicalSize::new(size.0, size.1))
                .with_decorations(false);
            frameless_window = true;
            if let Some((x, y)) = position {
                attributes = attributes.with_position(LogicalPosition::new(*x, *y));
            }
        }
    }
    // Hidden until it has drawn, as framed windows are, so it doesn't
    // flash an empty frame.
    if frameless_window {
        wgpu_bridge::hide_next_window_until_drawn();
    }
    let window = Arc::new(
        event_loop
            .create_window(attributes)
            .map_err(|error| OutputError::Window(error.to_string()))?,
    );
    #[cfg(target_os = "macos")]
    if covers_monitor.is_some() && raise {
        let raised = match covers_part {
            Some(area) => crate::macos::cover_part(&window, area),
            None => crate::macos::cover_screen(&window),
        };
        if let Err(error) = raised {
            eprintln!("[opal-output] {id}: could not raise the window above the menu bar: {error}");
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (id, covers_part, raise);
    Ok((window, covers_monitor))
}

fn create_output(
    shared: &Arc<Shared>,
    event_loop: &ActiveEventLoop,
    id: OutputId,
    config: &OutputConfig,
    fit: monitors::Fit,
    receiver: Receiver<Command>,
) -> Result<Created, OutputError> {
    let (window, covers_monitor) = create_window(event_loop, id, config, fit)?;
    // The pointer never shows over the audience's screen; over an output in
    // an ordinary window (for rehearsing, or on the main window's screen)
    // it does.
    window.set_cursor_visible(covers_monitor.is_none() || fit == monitors::Fit::Window);
    let target = match (&config.placement, &covers_monitor) {
        (Placement::Monitor(index) | Placement::Region { monitor: index, .. }, Some(monitor)) => {
            Some(monitors::info(
                *index,
                monitor,
                event_loop.primary_monitor().as_ref() == Some(monitor),
            ))
        }
        _ => None,
    };
    let gpu = &shared.gpu;
    let surface = gpu
        .instance
        .create_surface(window.clone())
        .map_err(|error| OutputError::Surface(error.to_string()))?;
    let capabilities = surface.get_capabilities(&gpu.adapter);
    // Blend in non-linear space, like the slide layers and video (output rule 8
    // in `docs/architecture.md`): prefer Bgra8Unorm, else any non-sRGB format.
    let format = capabilities
        .formats
        .iter()
        .copied()
        .find(|format| *format == wgpu::TextureFormat::Bgra8Unorm)
        .or_else(|| {
            capabilities
                .formats
                .iter()
                .copied()
                .find(|format| !format.is_srgb())
        })
        .ok_or_else(|| OutputError::Surface("no non-sRGB surface format".into()))?;
    let inner = window.inner_size();
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width: inner.width.max(1),
        height: inner.height.max(1),
        present_mode: wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: 2,
        alpha_mode: capabilities.alpha_modes[0],
        view_formats: vec![],
        color_space: wgpu::SurfaceColorSpace::Auto,
    };
    // Nothing else submits while the gate is closed, so a refusal means
    // something submitted from outside it; a few more tries, then the
    // output reports it can't open.
    let mut configured = gpu.gate.configure(&surface, &gpu.device, &config);
    for _ in 0..3 {
        if configured.is_ok() {
            break;
        }
        configured = gpu.gate.configure(&surface, &gpu.device, &config);
    }
    configured.map_err(OutputError::Surface)?;
    let refresh_hz = covers_monitor
        .or_else(|| window.current_monitor())
        .and_then(|monitor| monitor.refresh_rate_millihertz())
        .map_or(60.0, |mhz| f64::from(mhz) / 1000.0);

    let (size, stats) = {
        let registry = shared.registry();
        let entry = registry
            .outputs
            .get(&id)
            .ok_or(OutputError::NoSuchOutput(id))?;
        (entry.size.clone(), entry.stats.clone())
    };
    size.store(pack_size(config.width, config.height), Ordering::Release);
    {
        let mut stats = stats.lock().unwrap_or_else(PoisonError::into_inner);
        stats.size = (config.width, config.height);
        stats.refresh_hz = refresh_hz;
    }
    let opened_size = (config.width, config.height);
    let thread = render_thread::spawn(OutputRenderer {
        name: id.0.to_string(),
        gpu: gpu.clone(),
        cache: shared.cache.clone(),
        surface: Some(surface),
        config,
        stream: None,
        refresh_hz,
        pending_size: size,
        stats,
        commands: receiver,
        running: shared.running.clone(),
        first_frame: Some(Box::new({
            let window = window.id();
            move || opal_ui::wgpu_bridge::window_presented(window)
        })),
    })
    .map_err(|error| OutputError::Window(error.to_string()))?;
    Ok(Created {
        window,
        thread,
        size: opened_size,
        target,
    })
}

#[cfg(test)]
mod gate_tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::Duration;

    use opal_render::SubmitGate;

    use super::MainGate;

    /// Opening the editor window while the main thread is inside the gate
    /// (Slint drew a frame earlier in the same batch of events) closes it
    /// without waiting for itself, and keeps the outputs from submitting
    /// until the batch is done, as Slint configures the new window's
    /// surface.
    #[test]
    fn a_window_shown_mid_batch_keeps_the_outputs_waiting() {
        let gate = Arc::new(SubmitGate::default());
        let submitted = Arc::new(AtomicU32::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let output = {
            let (gate, submitted, stop) = (gate.clone(), submitted.clone(), stop.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    gate.submit(|| submitted.fetch_add(1, Ordering::SeqCst));
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
        };
        // Slint drew a frame: the main thread is inside.
        let state = MainGate::Open.entered(&gate);
        assert_eq!(state, MainGate::Entered);
        // Then a window is shown: closed (this would hang if the main
        // thread waited for itself).
        let state = state.closed(&gate);
        assert_eq!(state, MainGate::Closed);
        let before = submitted.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(submitted.load(Ordering::SeqCst), before);
        // A second change in the same batch changes nothing.
        let state = state.closed(&gate).entered(&gate);
        assert_eq!(state, MainGate::Closed);
        // The batch is done: the output carries on.
        assert_eq!(state.opened(&gate), MainGate::Open);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while submitted.load(Ordering::SeqCst) == before && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(submitted.load(Ordering::SeqCst) > before);
        stop.store(true, Ordering::SeqCst);
        output.join().unwrap();
    }
}

#[cfg(test)]
mod fake_tests {
    use super::parse_fake_monitors;

    #[test]
    fn fake_screens_read_as_monitors() {
        let monitors =
            parse_fake_monitors("1920x1080+0+0:Built-in; 1080x1920+-1080+-200:Stage").unwrap();
        assert_eq!(monitors.len(), 2);
        assert!(monitors[0].is_primary && !monitors[1].is_primary);
        assert_eq!(monitors[1].position, (-1080, -200));
        assert_eq!(monitors[1].size, (1080, 1920));
        assert_eq!(monitors[1].name.as_deref(), Some("Stage"));
        assert_eq!(parse_fake_monitors("big"), None);
        let retina = parse_fake_monitors("3024x1964@2+0+0").unwrap();
        assert!((retina[0].scale_factor - 2.0).abs() < f64::EPSILON);
    }
}

/// The screens the pointer is kept off (those an audience output covers)
/// and the ones it may use.
fn pointer_screens_of<'a>(
    outputs: impl Iterator<Item = &'a Entry>,
    monitors: &[MonitorInfo],
) -> crate::pointer_guard::Screens {
    let covered: Vec<usize> = outputs
        .filter(|entry| {
            entry.audience
                && !entry.windowed
                && !entry.monitor_lost
                && !entry.hidden
                && !entry.closing
        })
        .filter_map(|entry| entry.target.as_ref().map(|monitor| monitor.index))
        .collect();
    let mut screens = crate::pointer_guard::Screens::default();
    for monitor in monitors {
        let rect = pointer_rect(monitor);
        if covered.contains(&monitor.index) {
            screens.forbidden.push(rect);
        } else {
            screens.allowed.push(rect);
        }
    }
    screens
}

#[cfg(test)]
mod pointer_tests {
    use super::{Entry, MonitorInfo, OutputConfig, Placement, pointer_screens_of};

    fn monitor(index: usize, x: i32) -> MonitorInfo {
        MonitorInfo {
            index,
            name: None,
            position: (x, 0),
            size: (1920, 1080),
            scale_factor: 1.0,
            refresh_hz: None,
            is_primary: index == 0,
        }
    }

    fn output_on(monitors: &[MonitorInfo], index: usize, audience: bool) -> Entry {
        let mut entry = Entry::new(OutputConfig {
            title: String::new(),
            placement: Placement::Monitor(index),
        });
        entry.target = Some(monitors[index].clone());
        entry.audience = audience;
        entry
    }

    /// Screen 0 has the operator, 1 an audience output, 2 a stage display
    /// and 3 nothing of Opal's (it runs OBS).
    #[test]
    fn only_audience_outputs_keep_the_pointer_off_their_screens() {
        let monitors: Vec<MonitorInfo> = (0..4)
            .map(|i| monitor(i, i32::try_from(i).unwrap_or(0) * 1920))
            .collect();
        let outputs = [
            output_on(&monitors, 1, true),
            output_on(&monitors, 2, false),
        ];
        let screens = pointer_screens_of(outputs.iter(), &monitors);
        assert_eq!(screens.forbidden.len(), 1);
        assert_eq!(screens.forbidden[0].0, 1920.0);
        assert_eq!(screens.allowed.len(), 3);
        for free in [0.0, 2.0 * 1920.0, 3.0 * 1920.0] {
            assert!(
                screens
                    .allowed
                    .iter()
                    .any(|rect| (rect.0 - free).abs() < 0.5)
            );
        }
    }
}

/// A monitor's rectangle where the system puts the pointer: on macOS in
/// points (winit gives physical pixels, its scale times the points), and
/// in physical pixels elsewhere.
fn pointer_rect(monitor: &MonitorInfo) -> crate::pointer_guard::Rect {
    let scale = if cfg!(target_os = "macos") {
        monitor.scale_factor.max(0.1)
    } else {
        1.0
    };
    (
        f64::from(monitor.position.0) / scale,
        f64::from(monitor.position.1) / scale,
        f64::from(monitor.size.0) / scale,
        f64::from(monitor.size.1) / scale,
    )
}
