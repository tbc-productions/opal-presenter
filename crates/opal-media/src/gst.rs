//! Video and sound file playback with GStreamer: `playbin3`, with video
//! into an `appsink` that asks for NV12, uploaded to [`VideoFrames`] from
//! the sink's thread (or, for the interface, small RGBA pictures into a
//! [`LatestPicture`]), and sound to the chosen output.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_video as gst_video;
use gstreamer_video::prelude::*;
use opal_render::{LatestPicture, Nv12Frame, RgbaImage, VideoFrames};

use crate::{Playback, Progress, VideoSource};

/// Where a player's pictures go.
pub(crate) enum Pictures {
    /// Nowhere: only its sound is wanted.
    None,
    /// To outputs, on the GPU.
    Output(Arc<VideoFrames>),
    /// To the operator's interface, small and in CPU memory.
    Interface(Arc<LatestPicture>),
}

/// Turns a file path into a URI for `playbin3`. URIs are passed through.
pub fn uri_for(path: &str) -> Result<String, String> {
    if path.contains("://") {
        return Ok(path.to_owned());
    }
    let absolute = std::fs::canonicalize(path).map_err(|error| format!("{path}: {error}"))?;
    gst::glib::filename_to_uri(&absolute, None)
        .map(|uri| uri.to_string())
        .map_err(|error| error.to_string())
}

/// Plays `uri` in a loop into `frames`, without sound.
pub fn play_looping(frames: Arc<VideoFrames>, uri: &str) -> Result<VideoSource, String> {
    play(
        Some(frames),
        uri,
        &Playback {
            looped: true,
            volume: 0.0,
            ..Playback::default()
        },
    )
}

/// An appsink that uploads each NV12 frame to `frames`.
fn video_sink(frames: Arc<VideoFrames>) -> gst_app::AppSink {
    let appsink = gst_app::AppSink::builder()
        .caps(
            &gst_video::VideoCapsBuilder::new()
                .format(gst_video::VideoFormat::Nv12)
                .build(),
        )
        .max_buffers(2)
        .drop(true)
        .sync(true)
        .build();
    appsink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let caps = sample.caps().ok_or(gst::FlowError::NotNegotiated)?;
                let info = gst_video::VideoInfo::from_caps(caps)
                    .map_err(|_| gst::FlowError::NotNegotiated)?;
                let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
                let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info)
                    .map_err(|_| gst::FlowError::Error)?;
                let strides = frame.plane_stride();
                let (Ok(y), Ok(uv)) = (frame.plane_data(0), frame.plane_data(1)) else {
                    return Err(gst::FlowError::Error);
                };
                frames.upload(&Nv12Frame {
                    width: frame.width(),
                    height: frame.height(),
                    y,
                    y_stride: u32::try_from(strides[0]).unwrap_or(0),
                    uv,
                    uv_stride: u32::try_from(strides[1]).unwrap_or(0),
                });
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    appsink
}

/// A sink that keeps each picture, scaled to [`LatestPicture::WIDTH`]
/// pixels wide in RGBA, in `latest`.
fn interface_sink(latest: Arc<LatestPicture>) -> Result<gst::Element, String> {
    let make = |name: &str| {
        gst::ElementFactory::make(name)
            .build()
            .map_err(|error| format!("{name}: {error}"))
    };
    let convert = make("videoconvert")?;
    let scale = make("videoscale")?;
    let appsink = gst_app::AppSink::builder()
        .caps(
            &gst_video::VideoCapsBuilder::new()
                .format(gst_video::VideoFormat::Rgba)
                .width(i32::try_from(LatestPicture::WIDTH).unwrap_or(640))
                .pixel_aspect_ratio(gst::Fraction::new(1, 1))
                .build(),
        )
        .max_buffers(1)
        .drop(true)
        .sync(true)
        .build();
    // The first picture arrives while paused (prerolled), so a video held
    // at its start still shows it; later ones as it plays.
    let first = latest.clone();
    appsink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_preroll(move |sink| {
                let sample = sink.pull_preroll().map_err(|_| gst::FlowError::Eos)?;
                keep_picture(&first, &sample)
            })
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                keep_picture(&latest, &sample)
            })
            .build(),
    );
    let bin = gst::Bin::new();
    bin.add_many([&convert, &scale, appsink.upcast_ref()])
        .map_err(|error| error.to_string())?;
    gst::Element::link_many([&convert, &scale, appsink.upcast_ref()])
        .map_err(|error| error.to_string())?;
    let pad = convert
        .static_pad("sink")
        .ok_or_else(|| "videoconvert has no sink pad".to_owned())?;
    let ghost = gst::GhostPad::with_target(&pad).map_err(|error| error.to_string())?;
    bin.add_pad(&ghost).map_err(|error| error.to_string())?;
    Ok(bin.upcast())
}

/// Keeps `sample`'s picture (RGBA, as the interface sink's caps ask) in
/// `latest`.
fn keep_picture(
    latest: &LatestPicture,
    sample: &gst::Sample,
) -> Result<gst::FlowSuccess, gst::FlowError> {
    let caps = sample.caps().ok_or(gst::FlowError::NotNegotiated)?;
    let info = gst_video::VideoInfo::from_caps(caps).map_err(|_| gst::FlowError::NotNegotiated)?;
    let buffer = sample.buffer().ok_or(gst::FlowError::Error)?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info)
        .map_err(|_| gst::FlowError::Error)?;
    let (width, height) = (frame.width(), frame.height());
    let stride = usize::try_from(frame.plane_stride()[0]).unwrap_or(0);
    let row = width as usize * 4;
    let data = frame.plane_data(0).map_err(|_| gst::FlowError::Error)?;
    if stride < row || data.len() < stride * (height as usize).saturating_sub(1) + row {
        return Err(gst::FlowError::Error);
    }
    let mut pixels = Vec::with_capacity(row * height as usize);
    for line in data.chunks(stride).take(height as usize) {
        pixels.extend_from_slice(&line[..row]);
    }
    latest.put(RgbaImage {
        width,
        height,
        pixels,
    });
    Ok(gst::FlowSuccess::Ok)
}

/// Seeks to the part to play: from `start` to `end` (or the end of the
/// file). Without either, from the beginning.
fn seek_to_part(playbin: &gst::Element, playback: &Playback) -> Result<(), String> {
    seek_within(playbin, playback, 0.0)
}

/// Seeks to `seconds` into the part to play, keeping its end.
fn seek_within(playbin: &gst::Element, playback: &Playback, seconds: f64) -> Result<(), String> {
    let first = playback.start.unwrap_or(0.0).max(0.0);
    let mut at = first + seconds.max(0.0);
    if let Some(end) = playback.end {
        at = at.min(end.max(first));
    }
    let start = gst::ClockTime::from_nseconds(seconds_to_nanos(at));
    let (stop_type, stop) = match playback.end {
        Some(end) => (
            gst::SeekType::Set,
            gst::ClockTime::from_nseconds(seconds_to_nanos(end)),
        ),
        None => (gst::SeekType::None, gst::ClockTime::ZERO),
    };
    playbin
        .seek(
            1.0,
            gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
            gst::SeekType::Set,
            start,
            stop_type,
            stop,
        )
        .map_err(|error| error.to_string())
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "seconds are checked to be 0 or more, and far below u64::MAX nanoseconds"
)]
fn seconds_to_nanos(seconds: f64) -> u64 {
    (seconds.max(0.0) * 1e9) as u64
}

/// Pauses, plays on, restarts, seeks and sets the volume of a playing
/// file, and says how far it has got.
pub(crate) struct Control {
    playbin: gst::Element,
    playback: Playback,
    /// Held still; the player's thread reads it once the file is ready,
    /// to start playing or not.
    paused: Arc<AtomicBool>,
    /// Whether it starts again at its end; the player's thread reads it.
    looped: Arc<AtomicBool>,
}

impl Control {
    pub(crate) fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
        let _ = self.playbin.set_state(gst::State::Paused);
    }

    pub(crate) fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
        let _ = self.playbin.set_state(gst::State::Playing);
    }

    pub(crate) fn restart(&self) {
        self.paused.store(false, Ordering::Relaxed);
        if let Err(error) = seek_to_part(&self.playbin, &self.playback) {
            eprintln!("[opal-media] could not start again: {error}");
        }
        let _ = self.playbin.set_state(gst::State::Playing);
    }

    /// Goes back to the start point and holds there.
    pub(crate) fn rewind(&self) {
        self.paused.store(true, Ordering::Relaxed);
        let _ = self.playbin.set_state(gst::State::Paused);
        if let Err(error) = seek_to_part(&self.playbin, &self.playback) {
            eprintln!("[opal-media] could not go back to the start: {error}");
        }
    }

    pub(crate) fn set_looped(&self, looped: bool) {
        self.looped.store(looped, Ordering::Relaxed);
    }

    pub(crate) fn seek(&self, seconds: f64) {
        if let Err(error) = seek_within(&self.playbin, &self.playback, seconds) {
            eprintln!("[opal-media] could not seek: {error}");
        }
    }

    pub(crate) fn set_volume(&self, volume: f64) {
        self.playbin.set_property("volume", volume.clamp(0.0, 1.0));
    }

    #[allow(clippy::cast_precision_loss, reason = "lengths are far below 2^52 ns")]
    pub(crate) fn progress(&self) -> Progress {
        let first = self.playback.start.unwrap_or(0.0).max(0.0);
        let seconds = self
            .playbin
            .query_position::<gst::ClockTime>()
            .map_or(0.0, |at| at.nseconds() as f64 / 1e9);
        let length = self.playback.end.or_else(|| {
            self.playbin
                .query_duration::<gst::ClockTime>()
                .map(|d| d.nseconds() as f64 / 1e9)
        });
        Progress {
            seconds: (seconds - first).max(0.0),
            duration: length.map(|end| (end - first).max(0.0)),
            volume: self.playbin.property::<f64>("volume"),
            paused: self.paused.load(Ordering::Relaxed),
            looped: self.looped.load(Ordering::Relaxed),
        }
    }
}

/// Plays `uri`: its picture into `frames` (if given) and its sound to the
/// chosen output, as `playback` says. Returns once playing has started;
/// errors later go to the log.
pub fn play(
    frames: Option<Arc<VideoFrames>>,
    uri: &str,
    playback: &Playback,
) -> Result<VideoSource, String> {
    play_to(
        frames.map_or(Pictures::None, Pictures::Output),
        uri,
        playback,
    )
}

/// Plays `uri` with its pictures going to `pictures`.
pub(crate) fn play_to(
    pictures: Pictures,
    uri: &str,
    playback: &Playback,
) -> Result<VideoSource, String> {
    gst::init().map_err(|error| error.to_string())?;
    let failed = match &pictures {
        Pictures::Interface(latest) => Some(latest.clone()),
        _ => None,
    };
    let playbin = gst::ElementFactory::make("playbin3")
        .property("uri", uri)
        .property("volume", playback.volume.clamp(0.0, 1.0))
        .build()
        .map_err(|error| format!("playbin3: {error}"))?;
    match pictures {
        Pictures::Output(frames) => playbin.set_property("video-sink", video_sink(frames)),
        Pictures::Interface(latest) => {
            playbin.set_property("video-sink", interface_sink(latest)?);
        }
        Pictures::None => {
            if let Ok(fakesink) = gst::ElementFactory::make("fakesink").build() {
                playbin.set_property("video-sink", &fakesink);
            }
        }
    }
    if playback.volume <= 0.0 {
        if let Ok(fakesink) = gst::ElementFactory::make("fakesink").build() {
            playbin.set_property("audio-sink", &fakesink);
        }
    } else if let Some(sink) = playback.device.as_deref().and_then(sound_sink) {
        playbin.set_property("audio-sink", &sink);
    }
    // Paused first, so the part to play can be chosen before it starts.
    playbin
        .set_state(gst::State::Paused)
        .map_err(|error| format!("could not play {uri}: {error}"))?;
    let running = Arc::new(AtomicBool::new(true));
    let keep_going = running.clone();
    let mut playback = playback.clone();
    let looped = Arc::new(AtomicBool::new(playback.looped));
    let paused = Arc::new(AtomicBool::new(playback.paused));
    let control = Control {
        playbin: playbin.clone(),
        playback: playback.clone(),
        paused: paused.clone(),
        looped: looped.clone(),
    };
    let thread = std::thread::Builder::new()
        .name("opal-media player".into())
        .spawn(move || {
            let Some(bus) = playbin.bus() else { return };
            let mut started = false;
            while keep_going.load(Ordering::Relaxed) {
                let Some(message) = bus.timed_pop(gst::ClockTime::from_mseconds(100)) else {
                    continue;
                };
                match message.view() {
                    gst::MessageView::AsyncDone(..) if !started => {
                        started = true;
                        // The part to play, kept inside the clip: a start
                        // past its end would go round and round.
                        #[allow(
                            clippy::cast_precision_loss,
                            reason = "lengths are far below 2^52 ns"
                        )]
                        if let Some(length) = playbin
                            .query_duration::<gst::ClockTime>()
                            .map(|d| d.nseconds() as f64 / 1e9)
                            .filter(|l| *l > 0.0)
                        {
                            if let Some(start) = playback.start.as_mut() {
                                *start = start.min((length - 0.1).max(0.0));
                            }
                            let first = playback.start.unwrap_or(0.0);
                            playback.end =
                                playback.end.map(|e| e.min(length)).filter(|e| *e > first);
                        }
                        if (playback.start.is_some() || playback.end.is_some())
                            && let Err(error) = seek_to_part(&playbin, &playback)
                        {
                            eprintln!("[opal-media] could not seek: {error}");
                        }
                        // Held at its first picture until played.
                        if !paused.load(Ordering::Relaxed) {
                            let _ = playbin.set_state(gst::State::Playing);
                        }
                    }
                    gst::MessageView::Eos(..) if looped.load(Ordering::Relaxed) => {
                        if let Err(error) = seek_to_part(&playbin, &playback) {
                            eprintln!("[opal-media] loop seek failed: {error}");
                        }
                    }
                    gst::MessageView::Error(error) => {
                        eprintln!("[opal-media] {} ({:?})", error.error(), error.debug());
                        if let Some(latest) = &failed {
                            latest.fail();
                        }
                        break;
                    }
                    _ => {}
                }
            }
            let _ = playbin.set_state(gst::State::Null);
        })
        .map_err(|error| error.to_string())?;
    Ok(VideoSource::from_parts(running, thread).with_control(control))
}

/// How long to wait for the system to list its devices.
const LIST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// A kind of device to list, and what is known about listing it.
struct DeviceClass {
    /// GStreamer's class filter, such as `Audio/Sink`.
    filter: &'static str,
    /// What the devices are, for the log.
    what: &'static str,
    /// Set once listing has not answered in time: on some computers the
    /// system's device provider waits for something (a permission prompt, a
    /// run loop) that never comes, so Opal stops asking.
    gave_up: AtomicBool,
    /// Set while a listing runs, so callers meanwhile don't start more.
    listing: AtomicBool,
}

static SOUND_OUTPUTS: DeviceClass = DeviceClass {
    filter: "Audio/Sink",
    what: "sound outputs",
    gave_up: AtomicBool::new(false),
    listing: AtomicBool::new(false),
};

static CAMERAS: DeviceClass = DeviceClass {
    filter: "Video/Source",
    what: "cameras",
    gave_up: AtomicBool::new(false),
    listing: AtomicBool::new(false),
};

/// The system's devices of `class`, while `each` looks at them, on a thread
/// of its own so a provider that never answers can't hold up the caller.
/// `None` if it didn't answer within [`LIST_TIMEOUT`].
fn with_devices<T: Send + 'static>(
    class: &'static DeviceClass,
    each: impl FnOnce(&[gst::Device]) -> T + Send + 'static,
) -> Option<T> {
    if class.gave_up.load(Ordering::Relaxed) || class.listing.swap(true, Ordering::AcqRel) {
        return None;
    }
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name(format!("opal-media {}", class.what))
        .spawn(move || {
            let listed = (|| {
                gst::init().ok()?;
                let monitor = gst::DeviceMonitor::new();
                monitor.add_filter(Some(class.filter), None);
                monitor.start().ok()?;
                let devices: Vec<gst::Device> = monitor.devices().into_iter().collect();
                let found = each(&devices);
                monitor.stop();
                Some(found)
            })();
            let _ = send.send(listed);
        })
        .ok();
    let listed = receive.recv_timeout(LIST_TIMEOUT);
    class.listing.store(false, Ordering::Release);
    if let Ok(listed) = listed {
        listed
    } else {
        if !class.gave_up.swap(true, Ordering::Relaxed) {
            eprintln!("[opal-media] the system did not list its {}", class.what);
        }
        None
    }
}

/// The names of the devices in `devices`, each once.
fn names(devices: &[gst::Device]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for device in devices {
        let name = device.display_name().to_string();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The computer's cameras and capture devices, by name, each once.
#[must_use]
pub fn cameras() -> Vec<String> {
    with_devices(&CAMERAS, names).unwrap_or_default()
}

/// The computer's sound outputs, by name, each once.
#[must_use]
pub fn sound_outputs() -> Vec<String> {
    with_devices(&SOUND_OUTPUTS, names).unwrap_or_default()
}

/// Like [`with_devices`], but while another listing runs (such as the
/// outputs' regular one), waits for it to finish rather than giving up, so
/// a player gets the device it was asked for.
fn with_devices_waiting<T: Send + 'static>(
    class: &'static DeviceClass,
    each: impl FnOnce(&[gst::Device]) -> T + Send + 'static,
) -> Option<T> {
    let until = std::time::Instant::now() + LIST_TIMEOUT;
    while class.listing.load(Ordering::Acquire)
        && !class.gave_up.load(Ordering::Relaxed)
        && std::time::Instant::now() < until
    {
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    with_devices(class, each)
}

/// A sink that plays through the sound output named `name`, if there is one.
fn sound_sink(name: &str) -> Option<gst::Element> {
    let wanted = name.to_owned();
    let sink = with_devices_waiting(&SOUND_OUTPUTS, move |devices| {
        devices
            .iter()
            .find(|device| device.display_name() == wanted.as_str())
            .and_then(|device| device.create_element(None).ok())
    })
    .flatten();
    if sink.is_none() {
        eprintln!("[opal-media] no sound output called \"{name}\"; using the default");
    }
    sink
}

/// Reads `uri` without playing it: its picture's size and its length in
/// seconds, as far as it can within `timeout`.
#[must_use]
pub fn probe(uri: &str, timeout: std::time::Duration) -> (Option<(u32, u32)>, Option<f64>) {
    if gst::init().is_err() {
        return (None, None);
    }
    let appsink = gst_app::AppSink::builder().sync(false).build();
    let Ok(playbin) = gst::ElementFactory::make("playbin3")
        .property("uri", uri)
        .property("video-sink", &appsink)
        .build()
    else {
        return (None, None);
    };
    if let Ok(fakesink) = gst::ElementFactory::make("fakesink").build() {
        playbin.set_property("audio-sink", &fakesink);
    }
    if playbin.set_state(gst::State::Paused).is_err() {
        let _ = playbin.set_state(gst::State::Null);
        return (None, None);
    }
    let ready = playbin
        .state(gst::ClockTime::from_nseconds(
            u64::try_from(timeout.as_nanos()).unwrap_or(u64::MAX),
        ))
        .0
        .is_ok();
    let size = if ready {
        appsink
            .try_pull_preroll(gst::ClockTime::from_mseconds(200))
            .and_then(|sample| {
                let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
                Some((info.width(), info.height()))
            })
    } else {
        None
    };
    #[allow(clippy::cast_precision_loss, reason = "lengths are far below 2^52 ns")]
    let duration = ready
        .then(|| playbin.query_duration::<gst::ClockTime>())
        .flatten()
        .map(|d| d.nseconds() as f64 / 1e9);
    let _ = playbin.set_state(gst::State::Null);
    (size, duration)
}

/// The frame of `uri` `at` seconds in (or its last, for a shorter
/// video), as RGBA pixels at the video's own size, within `timeout`.
/// For thumbnails.
#[must_use]
pub fn frame_at(uri: &str, at: f64, timeout: std::time::Duration) -> Option<RgbaImage> {
    gst::init().ok()?;
    let appsink = gst_app::AppSink::builder()
        .caps(
            &gst_video::VideoCapsBuilder::new()
                .format(gst_video::VideoFormat::Rgba)
                .build(),
        )
        .sync(false)
        .build();
    let playbin = gst::ElementFactory::make("playbin3")
        .property("uri", uri)
        .property("video-sink", &appsink)
        .build()
        .ok()?;
    if let Ok(fakesink) = gst::ElementFactory::make("fakesink").build() {
        playbin.set_property("audio-sink", &fakesink);
    }
    let wait = gst::ClockTime::from_nseconds(u64::try_from(timeout.as_nanos()).unwrap_or(u64::MAX));
    let frame = (|| {
        playbin.set_state(gst::State::Paused).ok()?;
        playbin.state(wait).0.ok()?;
        #[allow(clippy::cast_precision_loss, reason = "lengths are far below 2^52 ns")]
        let length = playbin
            .query_duration::<gst::ClockTime>()
            .map(|d| d.nseconds() as f64 / 1e9);
        // Not past the end: a little before it, for a short video.
        let at = length.map_or(at, |length| at.min((length - 0.1).max(0.0)));
        if at > 0.0 {
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a moment within the video, in nanoseconds"
            )]
            let position = gst::ClockTime::from_nseconds((at * 1e9) as u64);
            if playbin
                .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, position)
                .is_ok()
            {
                let _ = playbin.state(wait);
            }
        }
        let sample = appsink.try_pull_preroll(gst::ClockTime::from_seconds(2))?;
        let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
        let buffer = sample.buffer()?;
        let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info).ok()?;
        let (width, height) = (frame.width(), frame.height());
        let stride = usize::try_from(frame.plane_stride()[0]).ok()?;
        let row = width as usize * 4;
        let data = frame.plane_data(0).ok()?;
        if stride < row || data.len() < stride * (height as usize).saturating_sub(1) + row {
            return None;
        }
        let mut pixels = Vec::with_capacity(row * height as usize);
        for line in data.chunks(stride).take(height as usize) {
            pixels.extend_from_slice(&line[..row]);
        }
        Some(RgbaImage {
            width,
            height,
            pixels,
        })
    })();
    let _ = playbin.set_state(gst::State::Null);
    frame
}

/// Plays the camera or capture device named `name` into `frames`, without
/// sound. Errors if the system doesn't list it (or doesn't answer).
pub fn play_camera(frames: Arc<VideoFrames>, name: &str) -> Result<VideoSource, String> {
    play_camera_to(Pictures::Output(frames), name)
}

/// Plays the camera or capture device named `name` with its pictures going
/// to `pictures`, without sound. A picture for the interface is told when
/// the device can't be opened or stops with an error.
pub(crate) fn play_camera_to(pictures: Pictures, name: &str) -> Result<VideoSource, String> {
    let failed = match &pictures {
        Pictures::Interface(latest) => Some(latest.clone()),
        _ => None,
    };
    let result = start_camera(pictures, name);
    if result.is_err()
        && let Some(latest) = &failed
    {
        latest.fail();
    }
    result
}

fn start_camera(pictures: Pictures, name: &str) -> Result<VideoSource, String> {
    let wanted = name.to_owned();
    let source = with_devices_waiting(&CAMERAS, move |devices| {
        devices
            .iter()
            .find(|device| device.display_name() == wanted.as_str())
            .and_then(|device| device.create_element(None).ok())
    })
    .flatten()
    .ok_or_else(|| format!("there is no camera called \"{name}\" on this computer"))?;
    let pipeline = gst::Pipeline::new();
    let convert = gst::ElementFactory::make("videoconvert")
        .build()
        .map_err(|error| error.to_string())?;
    let failed = match &pictures {
        Pictures::Interface(latest) => Some(latest.clone()),
        _ => None,
    };
    let sink: gst::Element = match pictures {
        Pictures::Output(frames) => {
            let sink = video_sink(frames);
            sink.set_property("sync", false);
            sink.upcast()
        }
        Pictures::Interface(latest) => interface_sink(latest)?,
        Pictures::None => gst::ElementFactory::make("fakesink")
            .build()
            .map_err(|error| error.to_string())?,
    };
    pipeline
        .add_many([&source, &convert, &sink])
        .map_err(|error| error.to_string())?;
    gst::Element::link_many([&source, &convert, &sink]).map_err(|error| error.to_string())?;
    pipeline
        .set_state(gst::State::Playing)
        .map_err(|error| format!("could not start {name}: {error}"))?;
    let running = Arc::new(AtomicBool::new(true));
    let keep_going = running.clone();
    let thread = std::thread::Builder::new()
        .name("opal-media camera".into())
        .spawn(move || {
            let Some(bus) = pipeline.bus() else { return };
            while keep_going.load(Ordering::Relaxed) {
                if let Some(message) = bus.timed_pop(gst::ClockTime::from_mseconds(100))
                    && let gst::MessageView::Error(error) = message.view()
                {
                    eprintln!("[opal-media] {} ({:?})", error.error(), error.debug());
                    if let Some(latest) = &failed {
                        latest.fail();
                    }
                    break;
                }
            }
            let _ = pipeline.set_state(gst::State::Null);
        })
        .map_err(|error| error.to_string())?;
    Ok(VideoSource::from_parts(running, thread))
}

/// Whether GStreamer's NDI plugin is there to send and receive NDI. It
/// loads only when it finds the NDI runtime.
pub(crate) fn has_ndi() -> bool {
    gst::init().is_ok()
        && gst::ElementFactory::find("ndisrc").is_some()
        && gst::ElementFactory::find("ndisink").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes a two-second 320 × 240 video with GStreamer's own test source,
    /// then reads it back.
    /// Writes a `seconds`-long 320 × 240 test video, ten frames a second,
    /// to `file`.
    fn make_video(file: &std::path::Path, seconds: u32) {
        gst::init().unwrap();
        let pipeline = gst::parse::launch(&format!(
            "videotestsrc num-buffers={} ! video/x-raw,width=320,height=240,framerate=10/1 \
             ! jpegenc ! avimux ! filesink location={}",
            seconds * 10,
            file.display()
        ))
        .unwrap();
        pipeline.set_state(gst::State::Playing).unwrap();
        let bus = pipeline.bus().unwrap();
        let _ = bus.timed_pop_filtered(
            gst::ClockTime::from_seconds(10),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        );
        pipeline.set_state(gst::State::Null).unwrap();
    }

    /// Waits up to five seconds for `check`.
    fn eventually(check: impl Fn() -> bool) -> bool {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < until {
            if check() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        false
    }

    #[test]
    fn previewing_shows_small_pictures_and_can_be_moved_through() {
        let dir = std::env::temp_dir().join(format!("opal-media-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clip.avi");
        make_video(&file, 4);

        let latest = Arc::new(LatestPicture::new());
        let playback = Playback {
            start: Some(1.0),
            volume: 0.5,
            ..Playback::default()
        };
        let player =
            VideoSource::preview_file(Some(latest.clone()), &file, &playback).expect("it plays");
        assert!(eventually(|| latest
            .since(0)
            .is_some_and(|(_, p)| p.is_some())));
        let (_, picture) = latest.since(0).unwrap();
        let picture = picture.unwrap();
        // 640 wide, keeping the 4:3 shape.
        assert_eq!((picture.width, picture.height), (640, 480));
        assert_eq!(picture.pixels.len(), 640 * 480 * 4);

        // Its length counts from its start point.
        assert!(eventually(|| player.progress().is_some_and(|p| p
            .duration
            .is_some_and(|d| (d - 3.0).abs() < 0.2))));
        player.seek(2.0);
        assert!(eventually(|| player
            .progress()
            .is_some_and(|p| p.seconds >= 1.9)));
        player.set_volume(0.25);
        player.pause();
        let progress = player.progress().unwrap();
        assert!((progress.volume - 0.25).abs() < 1e-6);
        assert!(progress.paused);
        player.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A background video's part (1 s to 2 s of a 4 s clip) goes round
    /// inside itself, and pausing holds its picture.
    #[test]
    fn a_looped_part_goes_round_and_pausing_holds_its_frame() {
        let dir = std::env::temp_dir().join(format!("opal-media-part-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clip.avi");
        make_video(&file, 4);

        let latest = Arc::new(LatestPicture::new());
        let playback = Playback {
            looped: true,
            start: Some(1.0),
            end: Some(2.0),
            volume: 0.0,
            ..Playback::default()
        };
        let player =
            VideoSource::preview_file(Some(latest.clone()), &file, &playback).expect("it plays");
        assert!(eventually(|| latest
            .since(0)
            .is_some_and(|(_, p)| p.is_some())));
        // Past its end and round again: always within its one second.
        std::thread::sleep(std::time::Duration::from_millis(1600));
        let progress = player.progress().expect("it plays");
        assert!(
            (0.0..=1.05).contains(&progress.seconds),
            "{}",
            progress.seconds
        );

        player.pause();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let (held, _) = latest.since(u64::MAX).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(latest.since(held).is_none(), "the picture moved on");
        player.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probing_reads_size_and_length() {
        let dir = std::env::temp_dir().join(format!("opal-media-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("clip.avi");
        make_video(&file, 2);

        let uri = uri_for(&file.to_string_lossy()).unwrap();
        let (size, duration) = probe(&uri, std::time::Duration::from_secs(5));
        assert_eq!(size, Some((320, 240)));
        let duration = duration.expect("a length");
        assert!((duration - 2.0).abs() < 0.2, "{duration}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
