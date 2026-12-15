//! Video, audio, camera, stream and NDI playback and capture.
//!
//! A generated test pattern and, with the `gstreamer` feature, video and
//! sound files ([`VideoSource::play_file`]). Pictures go to
//! [`opal_render::VideoFrames`], which the compositor draws behind slides.
//! Without the feature, playing a file says so instead.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use opal_render::{LatestPicture, TestPattern, VideoFrames};

#[cfg(feature = "gstreamer")]
pub mod gst;
pub mod ndi;

/// How far a playing file has got.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    /// Seconds played, from its start point.
    pub seconds: f64,
    /// How long it plays, from its start point to its end point (or the
    /// end of the file), once known.
    pub duration: Option<f64>,
    /// How loud, from 0 (silent) to 1.
    pub volume: f64,
    /// Whether it is paused.
    pub paused: bool,
    /// Whether it starts again at its end.
    pub looped: bool,
}

/// How to play a video or sound file.
#[derive(Debug, Clone, PartialEq)]
pub struct Playback {
    /// Start again at the end (or at `end`).
    pub looped: bool,
    /// Play from this many seconds in.
    pub start: Option<f64>,
    /// Stop (or loop) this many seconds in.
    pub end: Option<f64>,
    /// How loud, from 0 (silent) to 1.
    pub volume: f64,
    /// The sound output to play through, by name ([`sound_outputs`]);
    /// `None` for the computer's default.
    pub device: Option<String>,
    /// Held at its first picture once ready, until played (Preview: what
    /// is chosen waits for the operator).
    pub paused: bool,
    /// Also hands its sound to the NDI streams that send sound (what plays
    /// live, never Preview).
    pub to_streams: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            looped: false,
            start: None,
            end: None,
            volume: 1.0,
            device: None,
            paused: false,
            to_streams: false,
        }
    }
}

/// Whether this copy of Opal plays video and sound (built with
/// GStreamer).
#[must_use]
pub const fn plays_media() -> bool {
    cfg!(feature = "gstreamer")
}

/// Reads the file at `path` without playing it: its picture's width and
/// height, and its length in seconds, as far as it can within `timeout`.
/// Without the `gstreamer` feature it reads nothing.
#[must_use]
pub fn probe_file(path: &std::path::Path, timeout: Duration) -> (Option<(u32, u32)>, Option<f64>) {
    #[cfg(feature = "gstreamer")]
    {
        gst::uri_for(&path.to_string_lossy()).map_or((None, None), |uri| gst::probe(&uri, timeout))
    }
    #[cfg(not(feature = "gstreamer"))]
    {
        let _ = (path, timeout);
        (None, None)
    }
}

/// The frame of the video file at `path` `at` seconds in (or near its end,
/// for a shorter one), as RGBA pixels at the video's size, within
/// `timeout`. For thumbnails. Without the `gstreamer` feature, or for a
/// file it can't decode, `None`.
#[must_use]
pub fn video_frame(
    path: &std::path::Path,
    at: f64,
    timeout: Duration,
) -> Option<opal_render::RgbaImage> {
    #[cfg(feature = "gstreamer")]
    {
        gst::uri_for(&path.to_string_lossy())
            .ok()
            .and_then(|uri| gst::frame_at(&uri, at, timeout))
    }
    #[cfg(not(feature = "gstreamer"))]
    {
        let _ = (path, at, timeout);
        None
    }
}

/// The computer's sound outputs, by name, in the order the system lists
/// them. Empty without the `gstreamer` feature.
#[must_use]
pub fn sound_outputs() -> Vec<String> {
    #[cfg(feature = "gstreamer")]
    {
        gst::sound_outputs()
    }
    #[cfg(not(feature = "gstreamer"))]
    {
        Vec::new()
    }
}

/// The computer's cameras and capture devices, by name. Empty without the
/// `gstreamer` feature, or when the system doesn't list them in time.
#[must_use]
pub fn cameras() -> Vec<String> {
    #[cfg(feature = "gstreamer")]
    {
        gst::cameras()
    }
    #[cfg(not(feature = "gstreamer"))]
    {
        Vec::new()
    }
}

/// The NDI sources on the network, by name, such as
/// `STUDIO-PC (Camera 1)`. Empty without the `gstreamer` feature, without
/// the NDI runtime, or when none answer in time.
#[must_use]
pub fn ndi_sources() -> Vec<String> {
    #[cfg(feature = "gstreamer")]
    {
        gst::ndi_sources()
    }
    #[cfg(not(feature = "gstreamer"))]
    {
        Vec::new()
    }
}

/// An NDI stream Opal sends: frames pushed in go out as NDI video, under a
/// name other apps on the network list (after the computer's name). Stops
/// when dropped.
pub struct NdiSender {
    #[cfg(feature = "gstreamer")]
    inner: gst::NdiSend,
}

impl NdiSender {
    /// Starts sending as `name`, `size` pixels at `frame_rate` (numerator
    /// and denominator) frames a second. With `alpha` the frames keep their
    /// transparency. With `sound`, the sound of what plays live goes with
    /// the frames. Fails while NDI is off or can't be used.
    pub fn start(
        name: &str,
        size: (u32, u32),
        frame_rate: (u32, u32),
        alpha: bool,
        sound: bool,
    ) -> Result<Self, MediaError> {
        #[cfg(feature = "gstreamer")]
        {
            gst::NdiSend::start(name, size, frame_rate, alpha, sound)
                .map(|inner| Self { inner })
                .map_err(MediaError)
        }
        #[cfg(not(feature = "gstreamer"))]
        {
            let _ = (name, size, frame_rate, alpha, sound);
            Err(MediaError(
                "this copy of Opal was built without video playback".into(),
            ))
        }
    }

    /// Sends one frame of the stream's size; others are skipped. Never
    /// waits: a frame the network can't take yet is dropped.
    pub fn send(&self, frame: &opal_render::RgbaImage) {
        #[cfg(feature = "gstreamer")]
        self.inner.send(frame);
        #[cfg(not(feature = "gstreamer"))]
        let _ = frame;
    }
}

/// Why a file can't be played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaError(pub String);

impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MediaError {}

/// A running video source. Dropping it stops the source and waits for its
/// thread.
pub struct VideoSource {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// The player behind a file, for pausing and restarting.
    #[cfg(feature = "gstreamer")]
    control: Option<gst::Control>,
}

impl VideoSource {
    /// Generates a moving NV12 test pattern at 30 frames a second into
    /// `frames`, so the whole video path runs without a decoder.
    pub fn test_pattern(
        frames: Arc<VideoFrames>,
        width: u32,
        height: u32,
    ) -> std::io::Result<Self> {
        let running = Arc::new(AtomicBool::new(true));
        let keep_going = running.clone();
        let thread = std::thread::Builder::new()
            .name("opal-media test pattern".into())
            .spawn(move || {
                let mut pattern = TestPattern::new(width, height);
                let start = Instant::now();
                let period = Duration::from_secs_f64(1.0 / 30.0);
                let mut next = Instant::now();
                while keep_going.load(Ordering::Relaxed) {
                    frames.upload(&pattern.frame(start.elapsed().as_secs_f32()));
                    next += period;
                    std::thread::sleep(next.saturating_duration_since(Instant::now()));
                }
            })?;
        Ok(Self::from_parts(running, thread))
    }

    /// Plays the file at `path`: its picture into `frames` (if given) and
    /// its sound to the computer's default output, as `playback` says.
    pub fn play_file(
        frames: Option<Arc<VideoFrames>>,
        path: &std::path::Path,
        playback: &Playback,
    ) -> Result<Self, MediaError> {
        #[cfg(feature = "gstreamer")]
        {
            let uri = gst::uri_for(&path.to_string_lossy()).map_err(MediaError)?;
            gst::play(frames, &uri, playback).map_err(MediaError)
        }
        #[cfg(not(feature = "gstreamer"))]
        {
            let _ = (frames, path, playback);
            Err(MediaError(
                "this copy of Opal was built without video and sound playback".into(),
            ))
        }
    }

    /// Plays the file at `path` for the operator rather than the audience:
    /// small pictures into `picture` (if given) and its sound as `playback`
    /// says, so it can be checked before it goes live.
    pub fn preview_file(
        picture: Option<Arc<LatestPicture>>,
        path: &std::path::Path,
        playback: &Playback,
    ) -> Result<Self, MediaError> {
        #[cfg(feature = "gstreamer")]
        {
            let uri = gst::uri_for(&path.to_string_lossy()).map_err(MediaError)?;
            let pictures = picture.map_or(gst::Pictures::None, gst::Pictures::Interface);
            gst::play_to(pictures, &uri, playback).map_err(MediaError)
        }
        #[cfg(not(feature = "gstreamer"))]
        {
            let _ = (picture, path, playback);
            Err(MediaError(
                "this copy of Opal was built without video and sound playback".into(),
            ))
        }
    }

    pub(crate) fn from_parts(running: Arc<AtomicBool>, thread: JoinHandle<()>) -> Self {
        Self {
            running,
            thread: Some(thread),
            #[cfg(feature = "gstreamer")]
            control: None,
        }
    }

    #[cfg(feature = "gstreamer")]
    pub(crate) fn with_control(mut self, control: gst::Control) -> Self {
        self.control = Some(control);
        self
    }

    /// Plays a network stream (`srt://`, `rtmp://`, `rtsp://`, or an
    /// `https://` playlist): its picture into `frames` and its sound as
    /// `playback` says.
    pub fn play_stream(
        frames: Arc<VideoFrames>,
        url: &str,
        playback: &Playback,
    ) -> Result<Self, MediaError> {
        #[cfg(feature = "gstreamer")]
        {
            gst::play(Some(frames), url, playback).map_err(MediaError)
        }
        #[cfg(not(feature = "gstreamer"))]
        {
            let _ = (frames, url, playback);
            Err(MediaError(
                "this copy of Opal was built without video and sound playback".into(),
            ))
        }
    }

    /// Shows the camera or capture device named `name` (as [`cameras`]
    /// lists it), without sound.
    pub fn play_camera(frames: Arc<VideoFrames>, name: &str) -> Result<Self, MediaError> {
        #[cfg(feature = "gstreamer")]
        {
            gst::play_camera(frames, name).map_err(MediaError)
        }
        #[cfg(not(feature = "gstreamer"))]
        {
            let _ = (frames, name);
            Err(MediaError(
                "this copy of Opal was built without video playback".into(),
            ))
        }
    }

    /// Shows the NDI source named `name` (as [`ndi_sources`] lists it),
    /// with its sound when `playback`'s volume isn't 0.
    pub fn play_ndi(
        frames: Arc<VideoFrames>,
        name: &str,
        playback: &Playback,
    ) -> Result<Self, MediaError> {
        #[cfg(feature = "gstreamer")]
        {
            gst::play_ndi_to(gst::Pictures::Output(frames), name, playback).map_err(MediaError)
        }
        #[cfg(not(feature = "gstreamer"))]
        {
            let _ = (frames, name, playback);
            Err(MediaError(
                "this copy of Opal was built without video playback".into(),
            ))
        }
    }

    /// Shows the NDI source named `name` for the operator rather than the
    /// audience: small pictures into `picture`, without sound. When it
    /// can't be opened, stops, or goes away, `picture` is told.
    pub fn preview_ndi(picture: &Arc<LatestPicture>, name: &str) -> Result<Self, MediaError> {
        #[cfg(feature = "gstreamer")]
        {
            let playback = Playback {
                volume: 0.0,
                ..Playback::default()
            };
            gst::play_ndi_to(gst::Pictures::Interface(picture.clone()), name, &playback)
                .map_err(MediaError)
        }
        #[cfg(not(feature = "gstreamer"))]
        {
            picture.fail();
            let _ = name;
            Err(MediaError(
                "this copy of Opal was built without video playback".into(),
            ))
        }
    }

    /// Shows the camera or capture device named `name` for the operator
    /// rather than the audience: small pictures into `picture`, without
    /// sound. When it can't be opened, or stops with an error, `picture`
    /// is told ([`LatestPicture::failed`]).
    #[cfg_attr(
        not(feature = "gstreamer"),
        expect(
            clippy::needless_pass_by_value,
            reason = "with video playback, the picture is kept"
        )
    )]
    pub fn preview_camera(picture: Arc<LatestPicture>, name: &str) -> Result<Self, MediaError> {
        #[cfg(feature = "gstreamer")]
        {
            gst::play_camera_to(gst::Pictures::Interface(picture), name).map_err(MediaError)
        }
        #[cfg(not(feature = "gstreamer"))]
        {
            picture.fail();
            let _ = name;
            Err(MediaError(
                "this copy of Opal was built without video playback".into(),
            ))
        }
    }

    /// Shows a network stream for the operator rather than the audience:
    /// small pictures into `picture`, without sound. When it can't be
    /// opened, or stops with an error, `picture` is told.
    pub fn preview_stream(picture: &Arc<LatestPicture>, url: &str) -> Result<Self, MediaError> {
        #[cfg(feature = "gstreamer")]
        {
            let playback = Playback {
                volume: 0.0,
                ..Playback::default()
            };
            let result = gst::play_to(gst::Pictures::Interface(picture.clone()), url, &playback);
            if result.is_err() {
                picture.fail();
            }
            result.map_err(MediaError)
        }
        #[cfg(not(feature = "gstreamer"))]
        {
            picture.fail();
            let _ = url;
            Err(MediaError(
                "this copy of Opal was built without video playback".into(),
            ))
        }
    }

    /// Pauses a playing file, holding its picture.
    pub fn pause(&self) {
        #[cfg(feature = "gstreamer")]
        if let Some(control) = &self.control {
            control.pause();
        }
    }

    /// Plays a paused file on from where it was.
    pub fn resume(&self) {
        #[cfg(feature = "gstreamer")]
        if let Some(control) = &self.control {
            control.resume();
        }
    }

    /// Plays a file again from its start point.
    pub fn restart(&self) {
        #[cfg(feature = "gstreamer")]
        if let Some(control) = &self.control {
            control.restart();
        }
    }

    /// Takes a playing file back to its start point and holds it there.
    pub fn rewind(&self) {
        #[cfg(feature = "gstreamer")]
        if let Some(control) = &self.control {
            control.rewind();
        }
    }

    /// Makes a playing file start again at its end (or stop there).
    pub fn set_looped(&self, looped: bool) {
        #[cfg(feature = "gstreamer")]
        if let Some(control) = &self.control {
            control.set_looped(looped);
        }
        #[cfg(not(feature = "gstreamer"))]
        let _ = looped;
    }

    /// Moves a playing file to `seconds` from its start point (within its
    /// end point).
    pub fn seek(&self, seconds: f64) {
        #[cfg(feature = "gstreamer")]
        if let Some(control) = &self.control {
            control.seek(seconds);
        }
        #[cfg(not(feature = "gstreamer"))]
        let _ = seconds;
    }

    /// Sets how loud a playing file is, from 0 (silent) to 1.
    pub fn set_volume(&self, volume: f64) {
        #[cfg(feature = "gstreamer")]
        if let Some(control) = &self.control {
            control.set_volume(volume);
        }
        #[cfg(not(feature = "gstreamer"))]
        let _ = volume;
    }

    /// How far a playing file has got; `None` for other sources.
    #[must_use]
    pub fn progress(&self) -> Option<Progress> {
        #[cfg(feature = "gstreamer")]
        {
            self.control.as_ref().map(gst::Control::progress)
        }
        #[cfg(not(feature = "gstreamer"))]
        {
            None
        }
    }

    /// Stops the source and waits for its thread.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for VideoSource {
    fn drop(&mut self) {
        self.halt();
    }
}
