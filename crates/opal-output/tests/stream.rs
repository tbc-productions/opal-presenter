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
        }),
    });
    assert_eq!(
        system.status(id),
        Some(OutputStatus::Open { size: (64, 36) })
    );

    let started = Instant::now();
    std::thread::sleep(Duration::from_secs(1));
    let count = frames.lock().unwrap().len();
    // About 30 in a second; a busy test machine may manage fewer.
    assert!(
        (10..=32).contains(&count),
        "{count} frames in {:?}",
        started.elapsed()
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
