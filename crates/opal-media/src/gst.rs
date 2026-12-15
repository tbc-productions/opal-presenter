//! Video and sound file playback with GStreamer: `playbin3`, with video
//! into an `appsink` that asks for NV12, uploaded to [`VideoFrames`] from
//! the sink's thread (or, for the interface, small RGBA pictures into a
//! [`LatestPicture`]), and sound to the chosen output.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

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

/// The sound NDI streams take: 48 kHz stereo, as 32-bit floats.
const STREAM_SOUND_RATE: i32 = 48_000;
const STREAM_SOUND_CHANNELS: i32 = 2;

/// The NDI streams sending sound, each by its id with where its sound goes
/// in. Live media hands its sound to all of them.
static STREAM_SOUND: Mutex<Vec<(u64, gst_app::AppSrc)>> = Mutex::new(Vec::new());
static NEXT_STREAM_SOUND: AtomicU64 = AtomicU64::new(1);

/// How much sound a stream holds before more is dropped: half a second.
const STREAM_SOUND_HELD: u64 = 48_000 * 2 * 4 / 2;

fn stream_sound_caps() -> gst::Caps {
    gst::Caps::builder("audio/x-raw")
        .field("format", "F32LE")
        .field("layout", "interleaved")
        .field("rate", STREAM_SOUND_RATE)
        .field("channels", STREAM_SOUND_CHANNELS)
        .build()
}

/// Hands `buffer` to every NDI stream sending sound. Each copy is stamped
/// when its stream takes it, so it lines up with that stream's pictures.
fn share_sound(buffer: &gst::BufferRef) {
    let streams = STREAM_SOUND.lock().unwrap_or_else(PoisonError::into_inner);
    for (_, source) in streams.iter() {
        if source.current_level_bytes() >= STREAM_SOUND_HELD {
            continue;
        }
        let mut copy = buffer.copy();
        if let Some(copy) = copy.get_mut() {
            copy.set_pts(gst::ClockTime::NONE);
            copy.set_dts(gst::ClockTime::NONE);
        }
        let _ = source.push_buffer(copy);
    }
}

/// A sound output that plays through `output` and also hands the sound to
/// the NDI streams sending sound, as they want it.
fn shared_sound_output(output: gst::Element) -> Result<gst::Element, String> {
    let make = |factory: &str| {
        gst::ElementFactory::make(factory)
            .build()
            .map_err(|error| error.to_string())
    };
    let bin = gst::Bin::new();
    let tee = make("tee")?;
    let to_speakers = make("queue")?;
    let to_streams = make("queue")?;
    let convert = make("audioconvert")?;
    let resample = make("audioresample")?;
    let appsink = gst_app::AppSink::builder()
        .caps(&stream_sound_caps())
        // In step with the speakers, so the streams hear it when the room
        // does.
        .sync(true)
        .build();
    appsink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(|sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                if let Some(buffer) = sample.buffer() {
                    share_sound(buffer);
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    let appsink = appsink.upcast::<gst::Element>();
    bin.add_many([
        &tee,
        &to_speakers,
        &output,
        &to_streams,
        &convert,
        &resample,
        &appsink,
    ])
    .map_err(|error| error.to_string())?;
    gst::Element::link_many([&tee, &to_speakers, &output]).map_err(|error| error.to_string())?;
    gst::Element::link_many([&tee, &to_streams, &convert, &resample, &appsink])
        .map_err(|error| error.to_string())?;
    let pad = tee
        .static_pad("sink")
        .ok_or_else(|| "the tee has no input".to_owned())?;
    let ghost = gst::GhostPad::with_target(&pad).map_err(|error| error.to_string())?;
    bin.add_pad(&ghost).map_err(|error| error.to_string())?;
    Ok(bin.upcast())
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
    } else if playback.to_streams && crate::ndi::is_on() {
        // Live sound goes to the NDI streams too.
        let output = match playback.device.as_deref().and_then(sound_sink) {
            Some(sink) => sink,
            None => gst::ElementFactory::make("autoaudiosink")
                .build()
                .map_err(|error| error.to_string())?,
        };
        playbin.set_property("audio-sink", shared_sound_output(output)?);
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
    /// And the caps they must have, if any.
    caps: Option<&'static str>,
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
    caps: None,
    what: "sound outputs",
    gave_up: AtomicBool::new(false),
    listing: AtomicBool::new(false),
};

static CAMERAS: DeviceClass = DeviceClass {
    filter: "Video/Source",
    caps: None,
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
                let caps = class.caps.and_then(|caps| caps.parse::<gst::Caps>().ok());
                monitor.add_filter(Some(class.filter), caps.as_ref());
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

static NDI_SOURCES: DeviceClass = DeviceClass {
    filter: "Source/Network",
    caps: Some("application/x-ndi"),
    what: "NDI sources",
    gave_up: AtomicBool::new(false),
    listing: AtomicBool::new(false),
};

/// The NDI sources on the network, by name (such as
/// `STUDIO-PC (Camera 1)`), each once. Empty without GStreamer's NDI
/// plugin.
#[must_use]
pub fn ndi_sources() -> Vec<String> {
    if !has_ndi() {
        return Vec::new();
    }
    with_devices(&NDI_SOURCES, names).unwrap_or_default()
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

/// Plays the NDI source named `name` with its pictures going to
/// `pictures`, and its sound through `playback`'s device when its volume
/// isn't 0. A picture for the interface is told when the source can't be
/// opened, stops with an error, or goes away.
/// An NDI stream being sent: frames pushed in are sent as NDI video under
/// a name other apps list.
pub(crate) struct NdiSend {
    pipeline: gst::Pipeline,
    source: gst_app::AppSrc,
    /// Each frame's length.
    period: gst::ClockTime,
    size: (u32, u32),
    /// Its place in [`STREAM_SOUND`], while it sends sound.
    sound: Option<u64>,
}

impl NdiSend {
    /// Starts sending as `name`, `size` pixels at `frame_rate` (numerator
    /// and denominator) frames a second. With `alpha` the frames keep
    /// their transparency; otherwise they are sent opaque. With `sound`
    /// the live media's sound goes with them.
    pub(crate) fn start(
        name: &str,
        size: (u32, u32),
        frame_rate: (u32, u32),
        alpha: bool,
        sound: bool,
    ) -> Result<Self, String> {
        if !crate::ndi::is_on() {
            return Err("NDI is off".into());
        }
        if !has_ndi() {
            return Err("NDI isn't available: install the NDI runtime".into());
        }
        let (width, height) = size;
        let (numerator, denominator) = frame_rate;
        let format = if alpha {
            gst_video::VideoFormat::Rgba
        } else {
            gst_video::VideoFormat::Rgbx
        };
        let info = gst_video::VideoInfo::builder(format, width, height)
            .fps(gst::Fraction::new(
                i32::try_from(numerator).map_err(|error| error.to_string())?,
                i32::try_from(denominator).map_err(|error| error.to_string())?,
            ))
            .build()
            .map_err(|error| error.to_string())?;
        let caps = info.to_caps().map_err(|error| error.to_string())?;
        // Pictures and sound are stamped as they arrive, on the same
        // clock, so they stay together.
        let source = gst_app::AppSrc::builder()
            .caps(&caps)
            .format(gst::Format::Time)
            .is_live(true)
            .do_timestamp(true)
            .build();
        let sink = gst::ElementFactory::make("ndisink")
            .property("ndi-name", name)
            // Frames are already paced by whoever pushes them.
            .property("sync", false)
            .build()
            .map_err(|error| error.to_string())?;
        let pipeline = gst::Pipeline::new();
        pipeline
            .add_many([source.upcast_ref(), &sink])
            .map_err(|error| error.to_string())?;
        let sound_source = if sound {
            let sound_source = gst_app::AppSrc::builder()
                .caps(&stream_sound_caps())
                .format(gst::Format::Time)
                .is_live(true)
                .do_timestamp(true)
                .build();
            let combiner = gst::ElementFactory::make("ndisinkcombiner")
                .build()
                .map_err(|error| error.to_string())?;
            pipeline
                .add_many([sound_source.upcast_ref(), &combiner])
                .map_err(|error| error.to_string())?;
            source
                .link_pads(None, &combiner, Some("video"))
                .map_err(|error| error.to_string())?;
            sound_source
                .link_pads(None, &combiner, Some("audio"))
                .map_err(|error| error.to_string())?;
            combiner.link(&sink).map_err(|error| error.to_string())?;
            Some(sound_source)
        } else {
            source.link(&sink).map_err(|error| error.to_string())?;
            None
        };
        pipeline
            .set_state(gst::State::Playing)
            .map_err(|error| format!("the NDI stream won't start: {error}"))?;
        let period = gst::ClockTime::SECOND
            .mul_div_floor(u64::from(denominator), u64::from(numerator).max(1))
            .unwrap_or(gst::ClockTime::from_mseconds(33));
        let sound = sound_source.map(|sound_source| {
            let id = NEXT_STREAM_SOUND.fetch_add(1, Ordering::Relaxed);
            STREAM_SOUND
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((id, sound_source));
            id
        });
        Ok(Self {
            pipeline,
            source,
            period,
            size,
            sound,
        })
    }

    /// Sends one frame: tightly packed RGBA rows of the stream's size.
    /// Frames of another size are skipped.
    pub(crate) fn send(&self, frame: &RgbaImage) {
        if (frame.width, frame.height) != self.size {
            return;
        }
        // A frame the sender can't keep up with is dropped, never queued:
        // the stream stays live.
        let frame_bytes = frame.pixels.len() as u64;
        if self.source.current_level_bytes() >= frame_bytes * 2 {
            return;
        }
        let mut buffer = gst::Buffer::from_slice(frame.pixels.clone());
        if let Some(buffer) = buffer.get_mut() {
            buffer.set_duration(self.period);
        }
        let _ = self.source.push_buffer(buffer);
    }
}

impl Drop for NdiSend {
    fn drop(&mut self) {
        if let Some(id) = self.sound {
            STREAM_SOUND
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|(each, _)| *each != id);
        }
        let _ = self.source.end_of_stream();
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

pub(crate) fn play_ndi_to(
    pictures: Pictures,
    name: &str,
    playback: &Playback,
) -> Result<VideoSource, String> {
    let failed = match &pictures {
        Pictures::Interface(latest) => Some(latest.clone()),
        _ => None,
    };
    let result = start_ndi(pictures, name, playback);
    if result.is_err()
        && let Some(latest) = &failed
    {
        latest.fail();
    }
    result
}

fn start_ndi(pictures: Pictures, name: &str, playback: &Playback) -> Result<VideoSource, String> {
    if !crate::ndi::is_on() {
        return Err("NDI is off".into());
    }
    if !has_ndi() {
        return Err("NDI isn't available: install the NDI runtime".into());
    }
    let make = |factory: &str| {
        gst::ElementFactory::make(factory)
            .build()
            .map_err(|error| error.to_string())
    };
    let pipeline = gst::Pipeline::new();
    let source = gst::ElementFactory::make("ndisrc")
        .property("ndi-name", name)
        .build()
        .map_err(|error| error.to_string())?;
    let demux = make("ndisrcdemux")?;
    let convert = make("videoconvert")?;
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
        Pictures::None => make("fakesink")?,
    };
    pipeline
        .add_many([&source, &demux, &convert, &sink])
        .map_err(|error| error.to_string())?;
    source.link(&demux).map_err(|error| error.to_string())?;
    convert.link(&sink).map_err(|error| error.to_string())?;
    let sound = ndi_sound(&pipeline, playback)?;
    // The demuxer adds its video and audio pads once the source sends them.
    let video_in = convert.static_pad("sink");
    let sound_in = sound.as_ref().and_then(|bin| bin.static_pad("sink"));
    let pipeline_weak = pipeline.downgrade();
    demux.connect_pad_added(move |_, pad| {
        let target = if pad.name().starts_with("video") {
            video_in.as_ref()
        } else if pad.name().starts_with("audio") {
            sound_in.as_ref()
        } else {
            None
        };
        let linked = target.is_some_and(|target| pad.link(target).is_ok());
        if !linked && let Some(pipeline) = pipeline_weak.upgrade() {
            // Nowhere for it to go: drop it.
            if let Ok(drop) = gst::ElementFactory::make("fakesink")
                .property("sync", false)
                .build()
                && pipeline.add(&drop).is_ok()
                && let Some(drop_in) = drop.static_pad("sink")
            {
                let _ = pad.link(&drop_in);
                let _ = drop.sync_state_with_parent();
            }
        }
    });
    pipeline
        .set_state(gst::State::Playing)
        .map_err(|error| format!("could not start {name}: {error}"))?;
    watch_ndi(pipeline, failed)
}

/// The NDI source's sound, when `playback` wants it (its volume isn't 0):
/// converted, at its volume, and through its sound output. `None` when it
/// isn't wanted, and the source's sound is dropped.
fn ndi_sound(
    pipeline: &gst::Pipeline,
    playback: &Playback,
) -> Result<Option<gst::Element>, String> {
    let make = |factory: &str| {
        gst::ElementFactory::make(factory)
            .build()
            .map_err(|error| error.to_string())
    };
    if playback.volume <= 0.0 {
        return Ok(None);
    }
    let bin =
        gst::parse::bin_from_description("audioconvert ! audioresample ! volume name=volume", true)
            .map_err(|error| error.to_string())?;
    if let Some(volume) = bin.by_name("volume") {
        volume.set_property("volume", playback.volume.clamp(0.0, 1.0));
    }
    let output = match playback.device.as_deref() {
        Some(device) => sound_sink(device),
        None => None,
    };
    let output = match output {
        Some(output) => output,
        None => make("autoaudiosink")?,
    };
    output.set_property("sync", false);
    let output = if playback.to_streams {
        shared_sound_output(output)?
    } else {
        output
    };
    let bin = bin.upcast::<gst::Element>();
    pipeline
        .add_many([&bin, &output])
        .map_err(|error| error.to_string())?;
    bin.link(&output).map_err(|error| error.to_string())?;
    Ok(Some(bin))
}

/// Watches an NDI source's `pipeline` on a thread of its own, until it is
/// dropped or the source stops; `failed` is told when it stops.
fn watch_ndi(
    pipeline: gst::Pipeline,
    failed: Option<Arc<LatestPicture>>,
) -> Result<VideoSource, String> {
    let running = Arc::new(AtomicBool::new(true));
    let keep_going = running.clone();
    let thread = std::thread::Builder::new()
        .name("opal-media ndi".into())
        .spawn(move || {
            let Some(bus) = pipeline.bus() else { return };
            while keep_going.load(Ordering::Relaxed) {
                let Some(message) = bus.timed_pop(gst::ClockTime::from_mseconds(100)) else {
                    continue;
                };
                // The source stops sending (it timed out) or fails.
                let stopped = match message.view() {
                    gst::MessageView::Error(error) => {
                        eprintln!("[opal-media] {} ({:?})", error.error(), error.debug());
                        true
                    }
                    gst::MessageView::Eos(_) => true,
                    _ => false,
                };
                if stopped {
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

/// Whether NDI can be sent and received: the NDI runtime is installed and
/// GStreamer's NDI plugin is there. GStreamer remembers a plugin that
/// failed to load, so once the runtime is installed, the plugin is loaded
/// again by hand.
pub(crate) fn has_ndi() -> bool {
    let found = || {
        gst::ElementFactory::find("ndisrc").is_some()
            && gst::ElementFactory::find("ndisink").is_some()
    };
    // The plugin can be registered without the runtime: it loads the
    // runtime only when an element starts.
    if crate::ndi::runtime_version().is_none() || gst::init().is_err() {
        return false;
    }
    if found() {
        return true;
    }
    let Some(plugin) = gst::Registry::get().find_plugin("ndi") else {
        return false;
    };
    let Some(file) = plugin.filename() else {
        return false;
    };
    match gst::Plugin::load_file(&file) {
        Ok(plugin) => {
            gst::Registry::get().add_plugin(&plugin).ok();
            found()
        }
        Err(error) => {
            eprintln!("[opal-media] GStreamer's NDI plugin won't load: {error}");
            false
        }
    }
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

    #[test]
    fn live_sound_reaches_the_streams_sending_sound() {
        gst::init().unwrap();
        let taker = gst_app::AppSrc::builder()
            .caps(&stream_sound_caps())
            .format(gst::Format::Time)
            .build();
        STREAM_SOUND.lock().unwrap().push((u64::MAX, taker.clone()));
        let speakers = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .build()
            .unwrap();
        let output = shared_sound_output(speakers).unwrap();
        let source = gst::ElementFactory::make("audiotestsrc")
            .property("num-buffers", 20)
            .build()
            .unwrap();
        let pipeline = gst::Pipeline::new();
        pipeline.add_many([&source, &output]).unwrap();
        source.link(&output).unwrap();
        pipeline.set_state(gst::State::Playing).unwrap();
        let heard = eventually(|| taker.current_level_bytes() > 0);
        pipeline.set_state(gst::State::Null).unwrap();
        STREAM_SOUND
            .lock()
            .unwrap()
            .retain(|(id, _)| *id != u64::MAX);
        assert!(heard, "the stream got the sound");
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

    /// With NDI off, an NDI source is never opened. With it on, a source
    /// sent from this computer is found on the network and shown; that
    /// part is skipped where the NDI runtime isn't installed.
    #[test]
    fn an_ndi_source_is_found_and_shown_only_while_ndi_is_on() {
        crate::ndi::set_on(false);
        let refused = Arc::new(LatestPicture::new());
        assert!(VideoSource::preview_ndi(&refused, "STUDIO-PC (Camera 1)").is_err());
        assert!(refused.failed());
        assert!(crate::NdiSender::start("Opal off", (64, 36), (30, 1), false, false).is_err());

        crate::ndi::set_on(true);
        if !has_ndi() {
            eprintln!("skipped: the NDI runtime isn't installed");
            return;
        }
        let name = format!("Opal test {}", std::process::id());
        let sender = gst::parse::launch(&format!(
            "videotestsrc is-live=true ! video/x-raw,format=UYVY,width=320,height=180,framerate=30/1 ! ndisink ndi-name=\"{name}\""
        ))
        .expect("the sender builds");
        sender.set_state(gst::State::Playing).unwrap();

        // NDI names a source "COMPUTER (name)".
        let ending = format!("({name})");
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let mut found = None;
        while found.is_none() && std::time::Instant::now() < until {
            found = ndi_sources()
                .into_iter()
                .find(|source| source.ends_with(&ending));
        }
        let found = found.expect("the source is found on the network");

        let latest = Arc::new(LatestPicture::new());
        let player = VideoSource::preview_ndi(&latest, &found).expect("it opens");
        assert!(eventually(|| latest
            .since(0)
            .is_some_and(|(_, p)| p.is_some())));
        player.stop();
        sender.set_state(gst::State::Null).unwrap();

        // Opal's own stream is found and shows what it is sent.
        let name = format!("Opal stream {}", std::process::id());
        let stream =
            crate::NdiSender::start(&name, (64, 36), (30, 1), false, true).expect("it starts");
        let frame = RgbaImage {
            width: 64,
            height: 36,
            pixels: [255, 0, 0, 255].repeat(64 * 36),
        };
        let sending = Arc::new(AtomicBool::new(true));
        let pusher = {
            let sending = sending.clone();
            std::thread::spawn(move || {
                while sending.load(Ordering::Relaxed) {
                    stream.send(&frame);
                    std::thread::sleep(std::time::Duration::from_millis(33));
                }
            })
        };
        let ending = format!("({name})");
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let mut found = None;
        while found.is_none() && std::time::Instant::now() < until {
            found = ndi_sources()
                .into_iter()
                .find(|source| source.ends_with(&ending));
        }
        let found = found.expect("Opal's stream is found on the network");
        let latest = Arc::new(LatestPicture::new());
        let player = VideoSource::preview_ndi(&latest, &found).expect("it opens");
        assert!(eventually(|| latest
            .since(0)
            .is_some_and(|(_, p)| p.is_some())));
        player.stop();
        sending.store(false, Ordering::Relaxed);
        pusher.join().unwrap();
        crate::ndi::set_on(false);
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
