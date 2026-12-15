//! A background video playing in the editors: the theme editor's canvas
//! and the slide beside the words in the song and slides editor. The
//! video plays silently and goes round between its start and end (a live
//! feed's camera or stream shows as it comes, silently too), its
//! frames uploaded to the previews' own renderer, and each picture is
//! composed by the renderer exactly as the outputs compose theirs (the
//! slide's layers over the playing video).
//!
//! Playing is view state, like the theme editor's transition Play: it is
//! not a change to the theme. It stops when the editor closes or hides,
//! and the pictures are drawn at a modest rate so the outputs keep every
//! frame.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use opal_media::{Playback, VideoSource};
use opal_render::VideoFrames;

/// How long a video may take to show its first frame before it counts as
/// one that can't be played.
const FIRST_FRAME: Duration = Duration::from_secs(5);

/// Where the pictures come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A video file.
    File(PathBuf),
    /// A live feed's camera or capture device, by name.
    Camera(String),
    /// A live feed's network stream, by address.
    Stream(String),
    /// A live feed's NDI source, by name.
    Ndi(String),
}

impl Source {
    /// Whether it is a live feed (a camera or stream) rather than a file.
    pub const fn is_feed(&self) -> bool {
        !matches!(self, Self::File(_))
    }
}

/// What should play.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    /// The video file, or the live feed.
    pub source: Source,
    /// The part to play, as set (seconds; `None` for the clip's start or
    /// end).
    pub start: Option<f64>,
    pub end: Option<f64>,
    /// How it fills the screen.
    pub placement: opal_model::media::VideoPlacement,
}

/// Why a video isn't playing, as a Fluent message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// This copy of Opal plays no video.
    NoPlayback,
    /// The file couldn't be played.
    Unplayable,
    /// A live feed's camera couldn't be opened.
    CameraUnavailable,
    /// A live feed's stream couldn't be opened.
    StreamUnavailable,
    /// A live feed's NDI source couldn't be found.
    NdiUnavailable,
    /// A live feed is an NDI source, and NDI is off.
    NdiOff,
}

impl Problem {
    pub const fn fluent(self) -> &'static str {
        match self {
            Self::NoPlayback => "editor-video-no-playback",
            Self::Unplayable => "editor-video-unplayable",
            // As Preview says it.
            Self::CameraUnavailable => "preview-feed-failed",
            Self::StreamUnavailable => "preview-feed-failed-stream",
            Self::NdiUnavailable => "preview-feed-failed-ndi",
            Self::NdiOff => "preview-feed-ndi-off",
        }
    }
}

/// The video playing, and what is known about it.
pub struct EditorVideo {
    frames: Arc<VideoFrames>,
    player: Option<VideoSource>,
    wanted: Wanted,
    /// The part actually played, kept inside the clip once its length is
    /// known.
    part: (f64, Option<f64>),
    paused: bool,
    /// Paused before the first frame: pause once it has come.
    pause_on_first: bool,
    started: Instant,
    problem: Option<Problem>,
    /// The clip's whole length, once read (on a thread of its own).
    length: Arc<Mutex<Option<f64>>>,
    /// The frame count last drawn.
    drawn: u64,
}

/// Where a playing video is, for the controls.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoState {
    pub paused: bool,
    /// Seconds into the clip, once known.
    pub position: Option<f64>,
    /// The clip's whole length, once known.
    pub length: Option<f64>,
    pub problem: Option<Problem>,
    /// A live feed's camera, by name (for the words when it can't be
    /// opened).
    pub camera: Option<String>,
    /// It is a live feed: nothing to pause, and no time to show.
    pub feed: bool,
    /// A start or end the clip can't keep, as a Fluent message: it plays
    /// anyway, from its last moment or to its end.
    pub caution: Option<&'static str>,
}

impl EditorVideo {
    /// Starts playing `wanted` into frames on `gpu`, paused (on its first
    /// frame) when `paused`.
    pub fn start(gpu: &opal_render::Gpu, wanted: Wanted, paused: bool) -> Self {
        let frames = Arc::new(VideoFrames::new(gpu));
        frames.set_placement(wanted.placement);
        let length = Arc::new(Mutex::new(None));
        // A live feed has no length.
        if let Source::File(path) = &wanted.source {
            let found = length.clone();
            let path = path.clone();
            let _ = std::thread::Builder::new()
                .name("opal-ui video length".into())
                .spawn(move || {
                    let (_, seconds) = opal_media::probe_file(&path, Duration::from_secs(5));
                    if let Ok(mut length) = found.lock() {
                        *length = seconds;
                    }
                });
        }
        let mut video = Self {
            frames,
            player: None,
            part: opal_model::media::clip_part(wanted.start, wanted.end, None),
            wanted,
            paused,
            pause_on_first: paused,
            started: Instant::now(),
            problem: None,
            length,
            drawn: 0,
        };
        video.play();
        video
    }

    fn play(&mut self) {
        let (start, end) = self.part;
        let playback = Playback {
            looped: true,
            start: Some(start).filter(|s| *s > 0.0),
            end,
            // Editors are silent.
            volume: 0.0,
            device: None,
            paused: false,
            to_streams: false,
        };
        self.started = Instant::now();
        let frames = self.frames.clone();
        let player = match &self.wanted.source {
            Source::File(path) => VideoSource::play_file(Some(frames), path, &playback),
            Source::Camera(name) => VideoSource::play_camera(frames, name),
            Source::Ndi(name) => VideoSource::play_ndi(frames, name, &playback),
            Source::Stream(url) => VideoSource::play_stream(
                frames,
                url,
                &Playback {
                    looped: false,
                    start: None,
                    end: None,
                    ..playback
                },
            ),
        };
        self.player = match player {
            Ok(player) => {
                self.problem = None;
                Some(player)
            }
            Err(error) => {
                eprintln!("[opal-ui] the background video won't play: {error}");
                self.problem = Some(if opal_media::plays_media() {
                    self.cannot_open()
                } else {
                    Problem::NoPlayback
                });
                None
            }
        };
    }

    /// Why nothing shows when what should play didn't open.
    fn cannot_open(&self) -> Problem {
        match self.wanted.source {
            Source::File(_) => Problem::Unplayable,
            Source::Camera(_) => Problem::CameraUnavailable,
            Source::Stream(_) => Problem::StreamUnavailable,
            Source::Ndi(_) if !opal_media::ndi::is_on() => Problem::NdiOff,
            Source::Ndi(_) => Problem::NdiUnavailable,
        }
    }

    /// The live feed's camera or NDI source, for the words saying it
    /// couldn't be opened.
    pub fn camera(&self) -> Option<&str> {
        match &self.wanted.source {
            Source::Camera(name) | Source::Ndi(name) => Some(name),
            Source::File(_) | Source::Stream(_) => None,
        }
    }

    /// Whether it plays `wanted` already; a change of placement alone is
    /// made in place.
    pub fn plays(&mut self, wanted: &Wanted) -> bool {
        let same = self.wanted.source == wanted.source
            && self.wanted.start == wanted.start
            && self.wanted.end == wanted.end;
        if same && self.wanted.placement != wanted.placement {
            self.frames.set_placement(wanted.placement);
            self.wanted.placement = wanted.placement;
        }
        same
    }

    /// The frames, once one has come.
    pub fn frames(&self) -> Option<&VideoFrames> {
        (self.frames.frames_uploaded() > 0).then_some(&*self.frames)
    }

    /// Pauses (holding the frame) or plays on.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if let Some(player) = &self.player {
            if paused && self.frames.frames_uploaded() == 0 {
                // Held on its first frame, once that has come.
                self.pause_on_first = true;
            } else if paused {
                player.pause();
            } else {
                self.pause_on_first = false;
                player.resume();
            }
        }
    }

    /// Looks at the player: pauses on the first frame when asked to, and
    /// notes a file that shows nothing. Returns whether there is a new
    /// frame to draw.
    pub fn tick(&mut self) -> bool {
        let uploaded = self.frames.frames_uploaded();
        if uploaded > 0 && self.pause_on_first {
            self.pause_on_first = false;
            if let Some(player) = &self.player {
                player.pause();
            }
        }
        if uploaded == 0
            && self.problem.is_none()
            && self.player.is_some()
            && self.started.elapsed() > FIRST_FRAME
        {
            self.problem = Some(self.cannot_open());
            self.player = None;
        }
        let new = uploaded != self.drawn;
        self.drawn = uploaded;
        new
    }

    /// Where it is, for the controls.
    pub fn state(&self) -> VideoState {
        let length = self.length.lock().ok().and_then(|l| *l);
        let progress = self.player.as_ref().and_then(VideoSource::progress);
        let position = progress.map(|p| {
            let (start, end) =
                opal_model::media::clip_part(self.wanted.start, self.wanted.end, length);
            let at = start + p.seconds.max(0.0);
            end.map_or(at, |end| at.min(end))
        });
        let start = self.wanted.start.unwrap_or(0.0);
        let caution = if length.is_some_and(|length| start >= length) {
            Some("editor-video-start-past-clip")
        } else if self.wanted.end.is_some_and(|end| end <= start) {
            Some("editor-video-end-before-start")
        } else {
            None
        };
        VideoState {
            paused: self.paused,
            position,
            length,
            problem: self.problem,
            camera: self.camera().map(str::to_owned),
            feed: self.wanted.source.is_feed(),
            caution,
        }
    }
}
