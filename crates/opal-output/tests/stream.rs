//! A windowless output (an NDI stream's) draws at its rate with no window
//! and no event loop, and stops when closed.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use opal_output::{FrameSink, OutputConfig, OutputStatus, OutputSystem, Placement, StreamConfig};
use opal_render::{Gpu, RgbaImage};

#[test]
fn a_stream_sends_frames_at_its_rate_until_closed() {
    let Ok(gpu) = Gpu::new() else {
        eprintln!("no GPU: skipped");
        return;
    };
    let system = OutputSystem::new(gpu).expect("the output system");
    let frames: Arc<Mutex<Vec<RgbaImage>>> = Arc::default();
    let sink = {
        let frames = frames.clone();
        FrameSink::new(move |frame| frames.lock().unwrap().push(frame))
    };
    let id = system.open(OutputConfig {
        title: "Stream".into(),
        placement: Placement::Stream(StreamConfig {
            size: (64, 36),
            frame_rate: (30, 1),
            sink,
            alpha: false,
        }),
    });
    assert_eq!(
        system.status(id),
        Some(OutputStatus::Open { size: (64, 36) })
    );

    // The first frame waits for the shaders to be built, which takes a
    // while on a cold start; time the rate from there.
    assert!(first_frame(&frames), "a first frame");
    let before = frames.lock().unwrap().len();
    let started = Instant::now();
    std::thread::sleep(Duration::from_secs(1));
    let count = frames.lock().unwrap().len() - before;
    let elapsed = started.elapsed();
    // About 30 a second, counted over the time that really passed, give or
    // take the few frames that finish together; a busy test machine may
    // manage fewer.
    let most = usize::try_from(elapsed.as_millis() * 30 / 1000).unwrap_or(usize::MAX) + 4;
    assert!(
        (10..=most).contains(&count),
        "{count} frames in {elapsed:?}"
    );
    let frame = frames.lock().unwrap()[0].clone();
    assert_eq!((frame.width, frame.height), (64, 36));
    assert_eq!(frame.pixels.len(), 64 * 36 * 4);
    // Nothing shown: black.
    assert_eq!(frame.pixel(10, 10), [0, 0, 0, 255]);

    system.close(id);
    std::thread::sleep(Duration::from_millis(200));
    let after = frames.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(frames.lock().unwrap().len(), after, "no frames once closed");
}

#[test]
fn a_transparent_stream_is_clear_where_nothing_is_shown() {
    let Ok(gpu) = Gpu::new() else {
        eprintln!("no GPU: skipped");
        return;
    };
    let system = OutputSystem::new(gpu).expect("the output system");
    let frames: Arc<Mutex<Vec<RgbaImage>>> = Arc::default();
    let sink = {
        let frames = frames.clone();
        FrameSink::new(move |frame| frames.lock().unwrap().push(frame))
    };
    let id = system.open(OutputConfig {
        title: "Transparent stream".into(),
        placement: Placement::Stream(StreamConfig {
            size: (32, 18),
            frame_rate: (30, 1),
            sink,
            alpha: true,
        }),
    });
    first_frame(&frames);
    system.close(id);
    let frame = frames.lock().unwrap().first().cloned().expect("a frame");
    assert_eq!(frame.pixel(5, 5), [0, 0, 0, 0]);
}

/// Waits up to 30 seconds for a stream's first frame.
fn first_frame(frames: &Mutex<Vec<RgbaImage>>) -> bool {
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until {
        if !frames.lock().unwrap().is_empty() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}
