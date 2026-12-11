//! Frame-timing measurements for one output.

use std::fmt::Write as _;
use std::time::Duration;

/// Frame timing for one output, collected by its render thread.
#[derive(Clone, Debug, Default)]
pub struct FrameStats {
    /// The output's size in pixels.
    pub size: (u32, u32),
    /// The refresh rate of the output's monitor, in hertz.
    pub refresh_hz: f64,
    /// Frames presented.
    pub frames: u64,
    /// Time between successive presents, in milliseconds.
    pub intervals_ms: Vec<f32>,
    /// Time spent waiting for a drawable, in milliseconds.
    pub acquire_ms: Vec<f32>,
    /// CPU time to record, submit and present each frame, in milliseconds.
    pub encode_ms: Vec<f32>,
    /// Intervals longer than 1.5 refresh periods.
    pub late: u64,
    /// Refresh periods with no new frame, estimated from long intervals.
    pub missed_vsyncs: u64,
    /// Times no drawable could be had (window hidden, surface lost).
    pub acquire_failures: u64,
    /// For each change (slide, blank), the time from the command arriving to
    /// the first frame showing it being presented, in milliseconds.
    pub change_latency_ms: Vec<f32>,
}

/// Keep at most this many samples per series, about two minutes at 120 Hz.
const MAX_SAMPLES: usize = 16_384;

fn push(series: &mut Vec<f32>, value: f32) {
    if series.len() >= MAX_SAMPLES {
        series.drain(..MAX_SAMPLES / 4);
    }
    series.push(value);
}

fn percentile(sorted: &[f32], p: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f32 * p).round() as usize;
    sorted[index]
}

/// Mean, p50, p95, p99 and maximum.
fn summarise(values: &[f32]) -> (f32, f32, f32, f32, f32) {
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mean = if sorted.is_empty() {
        0.0
    } else {
        sorted.iter().sum::<f32>() / sorted.len() as f32
    };
    (
        mean,
        percentile(&sorted, 0.5),
        percentile(&sorted, 0.95),
        percentile(&sorted, 0.99),
        sorted.last().copied().unwrap_or(0.0),
    )
}

impl FrameStats {
    fn period_ms(&self) -> Option<f32> {
        (self.refresh_hz > 0.0).then(|| 1000.0 / self.refresh_hz as f32)
    }

    /// Records the time since the previous present.
    pub fn record_interval(&mut self, interval: Duration) {
        let ms = interval.as_secs_f32() * 1000.0;
        push(&mut self.intervals_ms, ms);
        if let Some(period) = self.period_ms()
            && ms > period * 1.5
        {
            self.late += 1;
            self.missed_vsyncs += ((ms / period).round() as u64).saturating_sub(1);
        }
    }

    /// Records how long acquiring the drawable and encoding took.
    pub fn record_frame(&mut self, acquire: Duration, encode: Duration) {
        self.frames += 1;
        push(&mut self.acquire_ms, acquire.as_secs_f32() * 1000.0);
        push(&mut self.encode_ms, encode.as_secs_f32() * 1000.0);
    }

    /// Records the latency of a change.
    pub fn record_change_latency(&mut self, latency: Duration) {
        push(&mut self.change_latency_ms, latency.as_secs_f32() * 1000.0);
    }

    /// One line over the last `window` frames, for a status display.
    #[must_use]
    pub fn short_line(&self, window: usize) -> String {
        let recent = &self.intervals_ms[self.intervals_ms.len().saturating_sub(window)..];
        let (mean, _, p95, _, max) = summarise(recent);
        let fps = if mean > 0.0 { 1000.0 / mean } else { 0.0 };
        format!(
            "{}×{} @ {:.0} Hz | {:.1} fps | p95 {:.2} ms | max {:.1} ms | late {} | missed {}",
            self.size.0, self.size.1, self.refresh_hz, fps, p95, max, self.late, self.missed_vsyncs
        )
    }

    /// A full report. Skips the first second of frames, which include
    /// shader compilation and window set-up.
    #[must_use]
    pub fn report(&self, name: &str) -> String {
        let skip = (self.refresh_hz.max(60.0) as usize).min(self.intervals_ms.len());
        let intervals = &self.intervals_ms[skip..];
        let late = self.period_ms().map_or(0, |period| {
            intervals.iter().filter(|&&ms| ms > period * 1.5).count()
        });
        let mut out = String::new();
        let (mean, p50, p95, p99, max) = summarise(intervals);
        let _ = writeln!(
            out,
            "{name}: {}×{}, display {:.2} Hz, {} frames ({} measured after warm-up)",
            self.size.0,
            self.size.1,
            self.refresh_hz,
            self.frames,
            intervals.len()
        );
        let _ = writeln!(
            out,
            "  present interval ms: mean {mean:.3} p50 {p50:.3} p95 {p95:.3} p99 {p99:.3} max {max:.3}"
        );
        let _ = writeln!(
            out,
            "  late frames (>1.5 periods) after warm-up: {late}; total late {} ({} missed vsyncs); acquire failures {}",
            self.late, self.missed_vsyncs, self.acquire_failures
        );
        let (mean, p50, p95, _, max) =
            summarise(&self.acquire_ms[skip.min(self.acquire_ms.len())..]);
        let _ = writeln!(
            out,
            "  acquire wait ms: mean {mean:.3} p50 {p50:.3} p95 {p95:.3} max {max:.3}"
        );
        let (mean, p50, p95, _, max) = summarise(&self.encode_ms[skip.min(self.encode_ms.len())..]);
        let _ = writeln!(
            out,
            "  record+submit+present CPU ms: mean {mean:.3} p50 {p50:.3} p95 {p95:.3} max {max:.3}"
        );
        if !self.change_latency_ms.is_empty() {
            let (mean, _, _, _, max) = summarise(&self.change_latency_ms);
            let _ = writeln!(
                out,
                "  command to first changed frame ms: mean {mean:.2} max {max:.2} over {} changes",
                self.change_latency_ms.len()
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_frames_count_missed_vsyncs() {
        let mut stats = FrameStats {
            refresh_hz: 60.0,
            ..Default::default()
        };
        stats.record_interval(Duration::from_secs_f32(1.0 / 60.0));
        stats.record_interval(Duration::from_secs_f32(3.0 / 60.0));
        assert_eq!(stats.late, 1);
        assert_eq!(stats.missed_vsyncs, 2);
        assert!(stats.report("test").contains("missed vsyncs"));
    }

    #[test]
    fn series_are_bounded() {
        let mut stats = FrameStats::default();
        for _ in 0..MAX_SAMPLES * 2 {
            stats.record_interval(Duration::from_millis(8));
        }
        assert!(stats.intervals_ms.len() <= MAX_SAMPLES);
    }
}
