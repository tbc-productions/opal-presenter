//! One render thread per output. It owns the output's surface and draws and
//! presents every frame.
//!
//! Render threads never call winit (output rule 2): on macOS each
//! winit window call waits for the main thread, so an output would stall
//! whenever the interface is busy, and shutdown could deadlock. Everything a
//! render thread needs from the window (its size) arrives through atomics.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Shared clock origin so outputs showing the same animated gradient stay in
/// sync with each other and with the Live preview.
fn animation_epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

use opal_render::compositor::NO_FILTERS;
use opal_render::{
    Background, BackgroundRef, Compositor, Frame, Gpu, Picture, Readback, RgbaImage, ScreenState,
    Side, Slide, SlideCache, Transition, VideoFrames,
};

use crate::preview::{PreviewCounter, PreviewFrames};
use crate::stats::FrameStats;
use crate::types::OutputError;

/// What the rest of the program asks an output to do.
pub(crate) enum Command {
    Show(Option<Arc<Slide>>),
    /// Shows a slide at once, without a transition: a clock or countdown
    /// moving on a second.
    Replace(Option<Arc<Slide>>),
    Blank(bool),
    /// An alert over everything, or `None` to hide it.
    Overlay(Option<Arc<opal_render::Overlay>>),
    Fade(Duration),
    Transition(Transition),
    Video(Option<Arc<VideoFrames>>),
    /// The videos that play beneath the output's video, each in its
    /// place, the first at the bottom.
    Beneath(Vec<Arc<VideoFrames>>),
    /// Pictures of the web page laid over the output, drawn as the shown
    /// slide's background so Live and screenshots show the page too.
    Page(Option<Arc<VideoFrames>>),
    /// Draw the key (white where the picture is) instead of the picture.
    Key(bool),
    Screenshot(Sender<Result<RgbaImage, OutputError>>),
    /// Also draw every frame into this texture, for the live preview in the
    /// operator window, counting the frames that change it.
    Preview(Option<(wgpu::Texture, PreviewFrames)>),
    Close,
}

/// Packs a size into one atomic word.
pub(crate) fn pack_size(width: u32, height: u32) -> u64 {
    (u64::from(width) << 32) | u64::from(height)
}

fn unpack_size(packed: u64) -> (u32, u32) {
    ((packed >> 32) as u32, (packed & 0xffff_ffff) as u32)
}

/// What one output's render thread owns.
pub(crate) struct OutputRenderer {
    pub(crate) name: String,
    pub(crate) gpu: Gpu,
    pub(crate) cache: Arc<SlideCache>,
    /// The window's surface; `None` for a windowless output (a stream),
    /// which draws into `config`'s size and format and hands its frames
    /// to `stream`.
    pub(crate) surface: Option<wgpu::Surface<'static>>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) stream: Option<StreamOut>,
    pub(crate) refresh_hz: f64,
    pub(crate) pending_size: Arc<AtomicU64>,
    pub(crate) stats: Arc<Mutex<FrameStats>>,
    pub(crate) commands: Receiver<Command>,
    pub(crate) running: Arc<AtomicBool>,
    /// Called once the first frame is presented, so a window kept hidden
    /// until it has a picture can show.
    pub(crate) first_frame: Option<Box<dyn FnOnce() + Send>>,
}

/// Where a windowless output's frames go, and how often.
pub(crate) struct StreamOut {
    pub(crate) sink: crate::types::FrameSink,
    /// Time between frames.
    pub(crate) period: Duration,
    /// Keep the picture's transparency (see [`StreamConfig::alpha`]).
    ///
    /// [`StreamConfig::alpha`]: crate::types::StreamConfig::alpha
    pub(crate) alpha: bool,
}

/// Frames of a stream being read back at once, at most. Another frame
/// waits rather than piling more up behind a slow GPU.
const STREAM_READBACKS: usize = 3;

struct PendingShot {
    readback: Readback,
    replies: Vec<Sender<Result<RgbaImage, OutputError>>>,
}

struct Thread {
    out: OutputRenderer,
    compositor: Compositor,
    screen: ScreenState,
    video: Option<Arc<VideoFrames>>,
    /// The videos that play beneath it, the first at the bottom.
    beneath: Vec<Arc<VideoFrames>>,
    /// The picture they are drawn into, for the video to play over.
    under: opal_render::compositor::VideosBeneath,
    /// How many pictures the videos had when the last frame was drawn, to
    /// tell the frames that show a new one.
    video_seen: Option<u64>,
    /// Pictures of the web page over the output, if one is.
    page: Option<Arc<VideoFrames>>,
    /// How many pictures of the page there were at the last frame.
    page_seen: Option<u64>,
    /// How many pictures the shown slide's video background had at the last
    /// frame.
    backdrop_seen: Option<u64>,
    /// Draw the key instead of the picture.
    key: bool,
    shot_requests: Vec<Sender<Result<RgbaImage, OutputError>>>,
    shots_in_flight: Vec<PendingShot>,
    preview: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// Counts the preview frames the operator window should show.
    preview_counter: PreviewCounter,
    last_present: Option<Instant>,
    /// When the latest change arrived, until a frame showing it is presented.
    change_since: Option<Instant>,
    /// Something changed since the last frame was presented, so the next
    /// one must be drawn. While it is false and nothing moves, the thread
    /// sleeps instead of drawing the same picture again.
    dirty: bool,
    /// A stream's frames on their way back from the GPU, oldest first.
    stream_frames: std::collections::VecDeque<Readback>,
    /// When a stream's next frame is due.
    stream_due: Option<Instant>,
}

/// How long a still output sleeps between looks at its window size, when no
/// command wakes it first.
const IDLE_WAIT: Duration = Duration::from_millis(50);

/// Starts the render thread.
pub(crate) fn spawn(out: OutputRenderer) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name(format!("opal-output {}", out.name))
        .spawn(move || {
            let mut compositor = Compositor::new(&out.gpu);
            // Build every transition's pipeline now, so the first push or
            // wipe on air does not stall a frame.
            compositor.prepare(out.config.format);
            let thread = Thread {
                compositor,
                screen: ScreenState::new(Instant::now()),
                video: None,
                beneath: Vec::new(),
                under: opal_render::compositor::VideosBeneath::default(),
                video_seen: None,
                page: None,
                page_seen: None,
                backdrop_seen: None,
                key: false,
                shot_requests: Vec::new(),
                shots_in_flight: Vec::new(),
                preview: None,
                preview_counter: PreviewCounter::default(),
                last_present: None,
                change_since: None,
                dirty: true,
                stream_frames: std::collections::VecDeque::new(),
                stream_due: None,
                out,
            };
            thread.run();
        })
}

impl Thread {
    fn run(mut self) {
        while self.out.running.load(Ordering::Acquire) {
            if !self.handle_commands() {
                break;
            }
            if self.needs_frame() {
                if self.out.stream.is_some() {
                    self.stream_frame();
                } else {
                    self.frame();
                }
                continue;
            }
            // Nothing on screen would change: sleep until a command arrives
            // (or a moment passes, to notice a resize or closing).
            self.last_present = None;
            match self.out.commands.recv_timeout(IDLE_WAIT) {
                Ok(command) => {
                    if !self.apply(command) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        for reply in self.shot_requests.drain(..) {
            let _ = reply.send(Err(OutputError::Closed));
        }
        for shot in self.shots_in_flight.drain(..) {
            for reply in shot.replies {
                let _ = reply.send(Err(OutputError::Closed));
            }
        }
        // Dropping a surface may wait for the device like configuring one
        // does, so keep everyone else out meanwhile. The window itself is
        // dropped later, on the main thread.
        let OutputRenderer { gpu, surface, .. } = self.out;
        if let Some(surface) = surface {
            gpu.gate.exclusive(move || drop(surface));
        }
    }

    /// Applies queued commands. Returns false when the output should close.
    fn handle_commands(&mut self) -> bool {
        loop {
            let command = match self.out.commands.try_recv() {
                Ok(command) => command,
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            };
            if !self.apply(command) {
                return false;
            }
        }
    }

    /// True when the next frame would differ from the last one presented:
    /// something changed, a transition or scrolling alert is moving, video
    /// or a web page is playing, or a screenshot is waiting.
    fn needs_frame(&self) -> bool {
        // A stream sends at its rate whatever it shows.
        if self.out.stream.is_some() {
            return true;
        }
        if self.dirty || !self.shot_requests.is_empty() || !self.shots_in_flight.is_empty() {
            return true;
        }
        if self.video.is_some() || self.page.is_some() {
            return true;
        }
        let (w, h) = unpack_size(self.out.pending_size.load(Ordering::Acquire));
        if w != 0 && h != 0 && (w != self.out.config.width || h != self.out.config.height) {
            return true;
        }
        let now = Instant::now();
        if self.screen.is_animating(now) {
            return true;
        }
        let picture = self.screen.picture(now);
        let playing =
            |background: &Option<Background>| matches!(background, Some(Background::Video(..)));
        playing(&picture.to_background) || playing(&picture.from_background)
    }

    /// Applies one command. Returns false when the output should close.
    fn apply(&mut self, command: Command) -> bool {
        self.dirty = true;
        {
            let now = Instant::now();
            match command {
                Command::Show(slide) => {
                    let generation = self.screen.generation();
                    self.screen.show(slide, now);
                    if self.screen.generation() != generation {
                        self.change_since.get_or_insert(now);
                        self.preview_counter.changed();
                    }
                }
                Command::Replace(slide) => {
                    let generation = self.screen.generation();
                    let transition = self.screen.transition();
                    self.screen.set_transition(Transition::CUT);
                    self.screen.show(slide, now);
                    self.screen.set_transition(transition);
                    if self.screen.generation() != generation {
                        self.change_since.get_or_insert(now);
                        self.preview_counter.changed();
                    }
                }
                Command::Blank(blank) => {
                    let generation = self.screen.generation();
                    self.screen.set_blank(blank, now);
                    if self.screen.generation() != generation {
                        self.change_since.get_or_insert(now);
                        self.preview_counter.changed();
                    }
                }
                Command::Overlay(overlay) => {
                    let generation = self.screen.generation();
                    self.screen.set_overlay(overlay, now);
                    if self.screen.generation() != generation {
                        self.change_since.get_or_insert(now);
                        self.preview_counter.changed();
                    }
                }
                Command::Fade(fade) => self.screen.set_fade(fade),
                Command::Transition(transition) => {
                    self.screen.set_transition(transition);
                    self.preview_counter.changed();
                }
                Command::Video(video) => self.video = video,
                Command::Beneath(beneath) => self.beneath = beneath,
                Command::Page(page) => {
                    self.page = page;
                    self.preview_counter.changed();
                }
                Command::Key(key) => self.key = key,
                Command::Screenshot(reply) => self.shot_requests.push(reply),
                Command::Preview(preview) => {
                    let (texture, frames) = preview.unzip();
                    self.preview_counter = PreviewCounter::new(frames.unwrap_or_default());
                    self.preview = texture.map(|texture| {
                        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                        (texture, view)
                    });
                }
                Command::Close => return false,
            }
        }
        true
    }

    fn lock_stats(&self) -> std::sync::MutexGuard<'_, FrameStats> {
        self.out
            .stats
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Reconfigures the surface when the window has changed size. If wgpu
    /// refuses, the surface keeps its old size and this tries again on the
    /// next frame.
    fn reconfigure_if_resized(&mut self) {
        let (w, h) = unpack_size(self.out.pending_size.load(Ordering::Acquire));
        if w == 0 || h == 0 || (w == self.out.config.width && h == self.out.config.height) {
            return;
        }
        let Some(surface) = &self.out.surface else {
            return;
        };
        let mut config = self.out.config.clone();
        config.width = w;
        config.height = h;
        if self
            .out
            .gpu
            .gate
            .configure(surface, &self.out.gpu.device, &config)
            .is_err()
        {
            self.lock_stats().acquire_failures += 1;
            return;
        }
        self.out.config = config;
        self.lock_stats().size = (w, h);
        self.last_present = None;
    }

    /// Gets the next drawable, or `None` if the window is hidden or the
    /// surface needs reconfiguring.
    fn acquire(&mut self) -> Option<wgpu::SurfaceTexture> {
        let surface = self.out.surface.as_ref()?;
        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => Some(texture),
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                // Skipped this frame; if wgpu refuses, it's tried again on
                // the next.
                let _ =
                    self.out
                        .gpu
                        .gate
                        .configure(surface, &self.out.gpu.device, &self.out.config);
                self.lock_stats().acquire_failures += 1;
                None
            }
            _ => {
                // Hidden or timed out.
                self.lock_stats().acquire_failures += 1;
                None
            }
        }
    }

    /// Draws a stream's next frame when it is due, sleeping until then,
    /// and hands finished frames to its sink.
    fn stream_frame(&mut self) {
        let Some(period) = self.out.stream.as_ref().map(|stream| stream.period) else {
            return;
        };
        let now = Instant::now();
        let due = self.stream_due.unwrap_or(now);
        if due > now {
            self.send_stream_frames();
            // Commands still arrive meanwhile: a short sleep at a time.
            std::thread::sleep((due - now).min(Duration::from_millis(5)));
            return;
        }
        // Behind by more than a frame (the computer was busy): start the
        // count again rather than rushing to catch up.
        self.stream_due = Some(if now > due + period {
            now + period
        } else {
            due + period
        });
        self.send_stream_frames();
        if self.stream_frames.len() >= STREAM_READBACKS {
            self.lock_stats().acquire_failures += 1;
            return;
        }
        let (width, height) = (self.out.config.width, self.out.config.height);
        let picture = self.screen.picture(due);
        let animating = self.screen.is_animating(due) || moves_by_itself(&picture);
        let elapsed = due
            .saturating_duration_since(animation_epoch())
            .as_secs_f32();
        let video_now = self.videos_uploaded();
        let page_now = self.page.as_ref().map(|page| page.frames_uploaded());
        let video_fresh = video_now != self.video_seen || page_now != self.page_seen;
        self.video_seen = video_now;
        self.page_seen = page_now;
        let under = self.draw_beneath(&picture, (width, height));

        let target = opal_render::readback::readable_target(&self.out.gpu.device, width, height);
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let mut targets = Vec::with_capacity(2);
        targets.push((&view, opal_render::READBACK_FORMAT));
        if let Some((texture, view)) = &self.preview {
            targets.push((view, texture.format()));
        }
        let mut encoder =
            self.out
                .gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("stream frame"),
                });
        let video = video_over(self.video.as_deref(), under.as_ref());
        Self::composite(
            &mut self.compositor,
            &self.out,
            (video, self.page.as_deref(), self.key),
            (&mut encoder, &picture, &targets),
            (width, height),
            elapsed,
        );
        let readback = Readback::record(&self.out.gpu.device, &mut encoder, &target);
        let shot = (!self.shot_requests.is_empty())
            .then(|| Readback::record(&self.out.gpu.device, &mut encoder, &target));
        let commands = encoder.finish();
        let gpu = &self.out.gpu;
        let recorded = Instant::now();
        gpu.gate.submit(|| {
            gpu.queue.submit([commands]);
        });
        let submitted = Instant::now();
        if self.preview.is_some() {
            self.preview_counter.drawn(animating, video_fresh);
        }
        readback.map();
        self.stream_frames.push_back(readback);
        if let Some(shot) = shot {
            shot.map();
            self.shots_in_flight.push(PendingShot {
                readback: shot,
                replies: std::mem::take(&mut self.shot_requests),
            });
        }
        self.collect_screenshots();
        self.dirty = animating;
        self.record_present(recorded - now, submitted - recorded, submitted);
    }

    /// Hands each stream frame that is back from the GPU to the sink, in
    /// order, without waiting for the rest.
    fn send_stream_frames(&mut self) {
        let Some(stream) = &self.out.stream else {
            return;
        };
        if self.stream_frames.is_empty() {
            return;
        }
        let _ = self.out.gpu.device.poll(wgpu::PollType::Poll);
        while let Some(front) = self.stream_frames.front() {
            match front.try_take() {
                None => break,
                Some(Ok(image)) => (stream.sink.0)(image),
                Some(Err(error)) => {
                    eprintln!(
                        "[opal-output] {}: a frame wasn't read back: {error}",
                        self.out.name
                    );
                }
            }
            self.stream_frames.pop_front();
        }
    }

    fn frame(&mut self) {
        self.reconfigure_if_resized();
        let acquire_start = Instant::now();
        let surface_texture = self.acquire();
        let acquired = Instant::now();
        if surface_texture.is_none() {
            self.last_present = None;
            if self.shot_requests.is_empty() {
                self.collect_screenshots();
                // Keep the operator's preview moving while the window is
                // hidden (its monitor unplugged), at a gentler pace.
                let pause = if self.preview.is_some() { 16 } else { 8 };
                std::thread::sleep(Duration::from_millis(pause));
                if self.preview.is_none() {
                    return;
                }
            }
        }

        let (width, height) = (self.out.config.width, self.out.config.height);
        let period = Duration::from_secs_f64(1.0 / self.out.refresh_hz.max(24.0));
        // Time animation from when this frame should reach the screen, not
        // from when it happens to be drawn (output rule 10).
        let present_at = acquired + period;
        let picture = self.screen.picture(present_at);
        let animating = self.screen.is_animating(present_at) || moves_by_itself(&picture);
        let elapsed = present_at
            .saturating_duration_since(animation_epoch())
            .as_secs_f32();
        // Read before drawing: a picture that arrives meanwhile is counted
        // with the next frame, never missed.
        let video_now = self.videos_uploaded();
        let page_now = self.page.as_ref().map(|page| page.frames_uploaded());
        // A slide's own video background moves by itself too.
        let backdrop_now = match &picture.to_background {
            Some(Background::Video(frames, _)) => Some(frames.frames_uploaded()),
            _ => None,
        };
        let video_fresh = video_now != self.video_seen
            || page_now != self.page_seen
            || backdrop_now != self.backdrop_seen;
        self.backdrop_seen = backdrop_now;
        self.video_seen = video_now;
        self.page_seen = page_now;
        let under = self.draw_beneath(&picture, (width, height));

        let surface_view = surface_texture.as_ref().map(|texture| {
            texture
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default())
        });
        let shot_target = (!self.shot_requests.is_empty())
            .then(|| opal_render::readback::readable_target(&self.out.gpu.device, width, height));
        let shot_view = shot_target
            .as_ref()
            .map(|texture| texture.create_view(&wgpu::TextureViewDescriptor::default()));
        let mut targets = Vec::with_capacity(3);
        if let Some(view) = &surface_view {
            targets.push((view, self.out.config.format));
        }
        if let Some(view) = &shot_view {
            targets.push((view, opal_render::READBACK_FORMAT));
        }
        if let Some((texture, view)) = &self.preview {
            targets.push((view, texture.format()));
        }

        let mut encoder =
            self.out
                .gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("output frame"),
                });
        let video = video_over(self.video.as_deref(), under.as_ref());
        Self::composite(
            &mut self.compositor,
            &self.out,
            (video, self.page.as_deref(), self.key),
            (&mut encoder, &picture, &targets),
            (width, height),
            elapsed,
        );
        let readback = shot_target
            .as_ref()
            .map(|texture| Readback::record(&self.out.gpu.device, &mut encoder, texture));
        let commands = encoder.finish();
        // Deliberately no `window.pre_present_notify()`: see the module notes.
        let gpu = &self.out.gpu;
        gpu.gate.submit(|| {
            gpu.queue.submit([commands]);
            if let Some(texture) = surface_texture {
                gpu.queue.present(texture);
            }
        });
        let presented = Instant::now();
        // Counted once submitted, so the operator window, redrawing when
        // told, samples this frame or a later one.
        if self.preview.is_some() {
            self.preview_counter.drawn(animating, video_fresh);
        }

        if let Some(readback) = readback {
            readback.map();
            // One readback answers every request made before this frame.
            self.shots_in_flight.push(PendingShot {
                readback,
                replies: std::mem::take(&mut self.shot_requests),
            });
        }
        self.collect_screenshots();

        if surface_view.is_some() {
            // Drawn and shown. Stay dirty while it moves, so the frame that
            // finishes a transition is drawn too.
            self.dirty = animating;
            self.record_present(acquired - acquire_start, presented - acquired, presented);
        }
    }

    /// How many pictures the output's videos have had between them.
    fn videos_uploaded(&self) -> Option<u64> {
        let video = self.video.as_ref()?;
        let beneath = self.beneath.iter().map(|video| video.frames_uploaded());
        Some(video.frames_uploaded() + beneath.sum::<u64>())
    }

    /// Draws the videos that play beneath the output's video into one
    /// picture, for it to play over. `None` with none, or no video.
    fn draw_beneath(&mut self, picture: &Picture, size: (u32, u32)) -> Option<opal_render::Layer> {
        if self.video.is_none() || self.beneath.is_empty() {
            return None;
        }
        let videos: Vec<&VideoFrames> = self.beneath.iter().map(AsRef::as_ref).collect();
        let room = room_of(picture.to.as_ref());
        self.under
            .draw(&mut self.compositor, &self.out.gpu, &videos, room, size)
    }

    /// Records `picture` into `targets`, drawing (or reusing) its slides at
    /// the output's size. The video comes with the picture of the videos
    /// beneath it, if there are any.
    fn composite(
        compositor: &mut Compositor,
        out: &OutputRenderer,
        (video, page, key): (Option<BackgroundRef<'_>>, Option<&VideoFrames>, bool),
        (encoder, picture, targets): (
            &mut wgpu::CommandEncoder,
            &Picture,
            &[(&wgpu::TextureView, wgpu::TextureFormat)],
        ),
        (width, height): (u32, u32),
        time: f32,
    ) {
        let layer = |slide: &Option<Arc<Slide>>| match slide {
            Some(slide) => out.cache.get(slide, width, height).unwrap_or_else(|error| {
                eprintln!("[{}] {error}", out.name);
                None
            }),
            None => None,
        };
        let from = layer(&picture.from);
        let to = layer(&picture.to);
        let backdrop = |slide: &Option<Arc<Slide>>| match slide {
            Some(slide) => out
                .cache
                .backdrop(slide, width, height)
                .unwrap_or_else(|error| {
                    eprintln!("[{}] {error}", out.name);
                    None
                }),
            None => None,
        };
        let from_backdrop = backdrop(&picture.from);
        let to_backdrop = backdrop(&picture.to);
        let (from_gradient, to_gradient) = (
            gradient(picture.from.as_ref()),
            gradient(picture.to.as_ref()),
        );
        // Each picture's footer, when it stays still through transitions:
        // the old one fades into the new one.
        let footer_of = |slide: &Option<Arc<Slide>>| match slide {
            Some(slide) => out
                .cache
                .footer(slide, width, height)
                .unwrap_or_else(|error| {
                    eprintln!("[{}] {error}", out.name);
                    None
                }),
            None => None,
        };
        let footer = footer_of(&picture.to);
        let from_footer = footer_of(&picture.from);
        // An alert, with any scrolling words where they are this frame.
        let overlay = picture
            .overlay
            .as_ref()
            .map_or_else(Default::default, |overlay| {
                overlay
                    .layers(&out.cache, picture.overlay_age, width, height)
                    .unwrap_or_else(|error| {
                        eprintln!("[{}] {error}", out.name);
                        opal_render::OverlayLayers::default()
                    })
            });
        let ticker = overlay
            .ticker
            .as_ref()
            .map(|(layer, band, left)| opal_render::TickerFrame {
                layer,
                band: *band,
                left: *left,
            });
        // The output's video is the background of any slide without one
        // of its own, so it carries on through slide changes; never of
        // "nothing" (black, or the desktop), or a stopped video would show
        // through while a blank fades in or out.
        let from_video = video.filter(|_| shows_video(picture.from.as_ref()));
        let to_video = video.filter(|_| shows_video(picture.to.as_ref()));
        // A web page covers the shown slide, whatever its background, so
        // the page's pictures come before it; the slide going out keeps
        // its own.
        let page = page.map(|page| BackgroundRef::Video(page, &NO_FILTERS));
        compositor.draw(
            encoder,
            &Frame {
                from: Side {
                    layer: from.as_deref(),
                    background: picture
                        .from_background
                        .as_ref()
                        .map(Background::as_ref)
                        .or(from_gradient)
                        .or(from_backdrop.as_deref().map(BackgroundRef::Image))
                        .or(from_video),
                    room: room_of(picture.from.as_ref()),
                },
                to: Side {
                    layer: to.as_deref(),
                    background: page
                        .or_else(|| picture.to_background.as_ref().map(Background::as_ref))
                        .or(to_gradient)
                        .or(to_backdrop.as_deref().map(BackgroundRef::Image))
                        .or(to_video),
                    room: room_of(picture.to.as_ref()),
                },
                footer: footer.as_deref(),
                from_footer: from_footer.as_deref(),
                mix: picture.mix,
                transition: picture.transition,
                black: picture.black,
                overlay: overlay.layer.as_deref(),
                overlay_words: overlay.words.as_deref(),
                overlay_shift: picture.overlay.as_ref().map_or(0.0, |o| o.shift),
                overlay_mix: picture.overlay_mix,
                ticker,
                key,
                alpha: out.stream.as_ref().is_some_and(|stream| stream.alpha),
                time,
            },
            targets,
            (width, height),
        );
    }

    /// Notes a frame presented to the window.
    fn record_present(&mut self, acquire: Duration, encode: Duration, presented: Instant) {
        if let Some(first_frame) = self.out.first_frame.take() {
            first_frame();
        }
        let last_present = self.last_present.replace(presented);
        let change_since = self.change_since.take();
        let mut stats = self.lock_stats();
        stats.record_frame(acquire, encode);
        if let Some(last) = last_present {
            stats.record_interval(presented - last);
        }
        if let Some(since) = change_since {
            stats.record_change_latency(presented - since);
        }
    }

    /// Hands finished screenshots to whoever asked for them, without
    /// waiting for unfinished ones.
    fn collect_screenshots(&mut self) {
        if self.shots_in_flight.is_empty() {
            return;
        }
        let _ = self.out.gpu.device.poll(wgpu::PollType::Poll);
        self.shots_in_flight
            .retain(|shot| match shot.readback.try_take() {
                None => true,
                Some(result) => {
                    let result = result.map_err(|error| OutputError::Render(error.to_string()));
                    for reply in &shot.replies {
                        let _ = reply.send(result.clone());
                    }
                    false
                }
            });
    }
}

/// The output's video as a background, over the picture of the videos
/// beneath it when there are any.
fn video_over<'a>(
    video: Option<&'a VideoFrames>,
    under: Option<&'a opal_render::Layer>,
) -> Option<BackgroundRef<'a>> {
    let video = video?;
    Some(match under {
        Some(under) => BackgroundRef::VideoOver(video, under),
        None => BackgroundRef::Video(video, &NO_FILTERS),
    })
}

/// Whether the output's video plays behind one side of a picture: only
/// behind a slide. Black and the desktop show nothing, never the video.
fn shows_video(slide: Option<&Arc<Slide>>) -> bool {
    slide.is_some()
}

/// The safe area a slide that draws itself keeps to, for placing the
/// video on its page.
fn room_of(slide: Option<&Arc<Slide>>) -> Option<opal_model::theme::SafeArea> {
    slide?.drawn.as_ref()?.room()
}

/// A slide's moving gradient, drawn behind it in place of a still backdrop.
fn gradient(slide: Option<&Arc<Slide>>) -> Option<BackgroundRef<'_>> {
    slide
        .and_then(|slide| slide.animated_gradient.as_deref())
        .map(BackgroundRef::Gradient)
}

/// Whether either slide of `picture` has a moving gradient, so it is drawn
/// again every frame.
fn moves_by_itself(picture: &Picture) -> bool {
    [&picture.from, &picture.to]
        .into_iter()
        .flatten()
        .any(|slide| slide.animated_gradient.is_some())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use opal_render::Slide;

    use super::shows_video;

    /// After a video stops, the outputs blank to black; switching to the
    /// logo and back cross-fades between the logo and "nothing", which
    /// must stay black rather than show the stopped video's last picture.
    #[test]
    fn the_video_never_shows_behind_a_blank() {
        assert!(!shows_video(None));
        assert!(shows_video(Some(&Arc::new(Slide::default()))));
    }
}
