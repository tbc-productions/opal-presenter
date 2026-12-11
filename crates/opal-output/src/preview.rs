//! Telling the operator window when the live picture has something new.
//!
//! An output's render thread draws every frame into the operator's preview
//! texture, but the operator window only shows the texture when it redraws,
//! and a render thread cannot wake the interface. So the render thread
//! counts the frames that change the picture: each frame of a transition,
//! then one more, the first frame after it has finished; and each frame
//! that shows a new picture of a playing video. The interface watches the
//! count and redraws whenever it moves, so it shows what the audience
//! sees as it happens, and the last frame it shows after any change is the
//! finished slide, never one from the middle of the transition.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The count of live-picture frames worth showing, shared between a render
/// thread and the operator window.
#[derive(Clone, Debug, Default)]
pub struct PreviewFrames {
    count: Arc<AtomicU64>,
}

impl PreviewFrames {
    /// A new count, at zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many changed frames have been drawn. When it moves, the operator
    /// window redraws to show the newest.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Acquire)
    }

    fn bump(&self) {
        self.count.fetch_add(1, Ordering::AcqRel);
    }
}

/// The render thread's side: decides which drawn frames to count.
#[derive(Debug, Default)]
pub(crate) struct PreviewCounter {
    frames: PreviewFrames,
    /// Whether the finished picture has been drawn (and counted) since the
    /// last change.
    settled: bool,
}

impl PreviewCounter {
    pub(crate) fn new(frames: PreviewFrames) -> Self {
        Self {
            frames,
            settled: false,
        }
    }

    /// Something changed what the output shows (a slide, a blank, an
    /// alert), so the next frames are new.
    pub(crate) fn changed(&mut self) {
        self.settled = false;
    }

    /// A frame was drawn into the preview texture (and submitted), while a
    /// transition was still `animating` or not, and `fresh` when something
    /// that moves by itself (a video) had a new picture in it. Counts
    /// every frame of a transition, the first finished one and every
    /// fresh one; returns whether it counted.
    pub(crate) fn drawn(&mut self, animating: bool, fresh: bool) -> bool {
        if animating || fresh || !self.settled {
            self.settled = !animating;
            self.frames.bump();
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use opal_render::{ScreenState, Slide};

    use super::{PreviewCounter, PreviewFrames};

    /// Steps a fade frame by frame, as a render thread does, and keeps the
    /// pictures the operator window would be told about.
    #[test]
    fn the_last_frame_counted_after_a_change_is_the_finished_slide() {
        let t0 = Instant::now();
        let frames = PreviewFrames::new();
        let mut counter = PreviewCounter::new(frames.clone());
        let mut screen = ScreenState::new(t0);
        screen.set_fade(Duration::from_millis(500));
        let one = Some(Arc::new(Slide::from_text("one")));
        let two = Some(Arc::new(Slide::from_text("two")));
        screen.show(one, t0);

        let mut shown = Vec::new();
        let mut at = t0;
        let step = |screen: &mut ScreenState,
                    counter: &mut PreviewCounter,
                    shown: &mut Vec<_>,
                    at: Instant| {
            let picture = screen.picture(at);
            if counter.drawn(screen.is_animating(at), false) {
                shown.push(picture);
            }
        };
        // The first slide fades in and settles.
        for _ in 0..60 {
            at += Duration::from_millis(16);
            step(&mut screen, &mut counter, &mut shown, at);
        }
        let settled_count = frames.count();
        // Nothing new: no more frames are counted.
        for _ in 0..30 {
            at += Duration::from_millis(16);
            step(&mut screen, &mut counter, &mut shown, at);
        }
        assert_eq!(frames.count(), settled_count, "still frames aren't counted");

        // A change mid-way, then the frames run on past its end.
        screen.show(two.clone(), at);
        counter.changed();
        shown.clear();
        for _ in 0..60 {
            at += Duration::from_millis(16);
            step(&mut screen, &mut counter, &mut shown, at);
        }
        assert!(shown.len() > 2, "the transition's frames are counted");
        assert!(
            shown.iter().any(|picture| picture.from.is_some()),
            "some frames are mid-transition"
        );
        let last = shown.last().unwrap();
        assert!(last.from.is_none(), "the last is not mid-transition");
        assert!((last.mix - 1.0).abs() < 1e-6, "the last is fully faded in");
        assert_eq!(last.to, two, "the last is the new slide");
        assert_eq!(frames.count(), settled_count + shown.len() as u64);
    }

    /// A cut has no frames in between: the one changed frame is counted.
    #[test]
    fn a_cut_is_counted_once() {
        let frames = PreviewFrames::new();
        let mut counter = PreviewCounter::new(frames.clone());
        assert!(counter.drawn(false, false));
        assert!(!counter.drawn(false, false));
        counter.changed();
        assert!(counter.drawn(false, false));
        assert!(!counter.drawn(false, false));
        assert_eq!(frames.count(), 2);
    }

    /// A playing video's new pictures are counted, one each; the frames
    /// that show the same picture again are not.
    #[test]
    fn each_new_video_picture_is_counted_once() {
        let frames = PreviewFrames::new();
        let mut counter = PreviewCounter::new(frames.clone());
        assert!(counter.drawn(false, false));
        // A 30 frames a second video on a 60 Hz output.
        for _ in 0..10 {
            assert!(counter.drawn(false, true));
            assert!(!counter.drawn(false, false));
        }
        assert_eq!(frames.count(), 11);
    }
}
