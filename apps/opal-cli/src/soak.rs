//! The soak test: a headless Opal driven through services for a long time,
//! as an operator would, faster than any operator does, watching for
//! errors, slow commands and memory that keeps growing.
//!
//! It makes a throwaway library of made-up songs and a service, then goes
//! round and round: each entry goes live, its slides are stepped through
//! (and sometimes back), the output is blanked and unblanked, alerts come
//! and go, the library is searched, a song is changed and the change
//! undone, the panels are rearranged and the output is captured. Every
//! command goes through the core, as the interface's and MCP's do.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use opal_api::{
    AddToService, ApiError, ApplyLayoutPreset, Blank, BlankMode, CreateLibrary, Event,
    GetServiceState, GoToEntry, HideAlert, LayoutPreset, NewService, NextSlide, PreviousSlide,
    SaveItem, Search, SearchSort, ShowAlert, TakeScreenshot, Unblank, Undo,
};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::{Value, json};

pub const HELP: &str =
    "  opal-cli soak [--minutes N] [--report FILE]     drive a headless Opal through
                                                  services for N minutes (240
                                                  for the 1.0 soak test),
                                                  watching memory and timings
";

/// What a run must stay within to pass.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Memory may grow by at most this much after warming up, in MB.
    pub growth_mb: f64,
    /// 99 in 100 slide changes must take less than this, in milliseconds.
    pub slide_p99_ms: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            growth_mb: 64.0,
            slide_p99_ms: 50.0,
        }
    }
}

/// How a run went.
#[derive(Debug, Default)]
pub struct Report {
    /// How long it ran.
    pub ran: Duration,
    /// Commands and queries sent.
    pub commands: u64,
    /// Rounds through the service.
    pub rounds: u64,
    /// Unexpected errors, the first few in full.
    pub errors: u64,
    pub first_errors: Vec<String>,
    /// Milliseconds each slide change took.
    pub slide_ms: Vec<f64>,
    /// Milliseconds each screenshot took; empty when this computer has no
    /// GPU to draw with.
    pub screenshot_ms: Vec<f64>,
    /// Memory in use, in bytes, with the time it was measured.
    pub memory: Vec<(Duration, usize)>,
    /// When warming up ended.
    pub warmed: Duration,
}

/// The value below which `share` of `values` fall.
fn percentile(values: &[f64], share: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "an index into a short list"
    )]
    let index = ((sorted.len() - 1) as f64 * share).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

/// The middle of a few memory readings, to ignore one-off spikes.
fn middle(readings: &[usize]) -> Option<usize> {
    let mut sorted = readings.to_vec();
    sorted.sort_unstable();
    sorted.get(sorted.len() / 2).copied()
}

impl Report {
    /// How much memory grew after warming up, in MB: the middle of the last
    /// few readings against the middle of the first few after warming up.
    #[must_use]
    pub fn growth_mb(&self) -> Option<f64> {
        let after: Vec<usize> = self
            .memory
            .iter()
            .filter(|(at, _)| *at >= self.warmed)
            .map(|(_, bytes)| *bytes)
            .collect();
        if after.len() < 6 {
            return None;
        }
        let first = middle(&after[..3])?;
        let last = middle(&after[after.len() - 3..])?;
        #[allow(clippy::cast_precision_loss, reason = "megabytes to show")]
        Some((last as f64 - first as f64) / 1_048_576.0)
    }

    /// Why the run failed `limits`, if it did.
    #[must_use]
    pub fn problems(&self, limits: Limits) -> Vec<String> {
        let mut problems = Vec::new();
        if self.errors > 0 {
            problems.push(format!("{} commands failed", self.errors));
        }
        let p99 = percentile(&self.slide_ms, 0.99);
        if p99 > limits.slide_p99_ms {
            problems.push(format!(
                "slide changes were slow: 99 in 100 took up to {p99:.1} ms (the limit is {} ms)",
                limits.slide_p99_ms
            ));
        }
        if let Some(growth) = self.growth_mb()
            && growth > limits.growth_mb
        {
            problems.push(format!(
                "memory grew by {growth:.1} MB after warming up (the limit is {} MB)",
                limits.growth_mb
            ));
        }
        problems
    }

    /// The report, for people.
    #[must_use]
    pub fn summary(&self) -> String {
        let mb = |bytes: usize| {
            #[allow(clippy::cast_precision_loss, reason = "megabytes to show")]
            let mb = bytes as f64 / 1_048_576.0;
            mb
        };
        let memory = match (self.memory.first(), self.memory.last()) {
            (Some((_, first)), Some((_, last))) => format!(
                "{:.1} MB at the start, {:.1} MB at the end, growth after warming up: {}",
                mb(*first),
                mb(*last),
                self.growth_mb().map_or_else(
                    || "not enough readings".to_owned(),
                    |g| format!("{g:.1} MB")
                )
            ),
            _ => "not measured on this system".to_owned(),
        };
        let screenshots = if self.screenshot_ms.is_empty() {
            "none (no GPU to draw with)".to_owned()
        } else {
            format!(
                "{} taken, median {:.1} ms, 99 in 100 under {:.1} ms",
                self.screenshot_ms.len(),
                percentile(&self.screenshot_ms, 0.5),
                percentile(&self.screenshot_ms, 0.99)
            )
        };
        let mut out = format!(
            "Soak test: {:.1} minutes, {} rounds, {} commands, {} errors\n\
             Slide changes: {} made, median {:.2} ms, 99 in 100 under {:.2} ms, slowest {:.2} ms\n\
             Screenshots: {screenshots}\n\
             Memory: {memory}\n",
            self.ran.as_secs_f64() / 60.0,
            self.rounds,
            self.commands,
            self.errors,
            self.slide_ms.len(),
            percentile(&self.slide_ms, 0.5),
            percentile(&self.slide_ms, 0.99),
            percentile(&self.slide_ms, 1.0),
        );
        for error in &self.first_errors {
            let _ = writeln!(out, "  error: {error}");
        }
        out
    }
}

/// Words for made-up songs.
const WORDS: &[&str] = &[
    "morning", "light", "river", "mountain", "grace", "song", "field", "harvest", "shepherd",
    "valley", "evening", "star", "stone", "garden", "rain", "bread", "door", "path", "fire",
    "wind", "sea", "home", "hope", "joy", "peace", "praise", "rest", "rock", "shield", "voice",
];

/// A made-up song, the same every run.
fn song(n: usize) -> Value {
    let word = |i: usize| WORDS[(n * 7 + i * 13) % WORDS.len()];
    let line = |s: usize, l: usize| {
        format!(
            "The {} and the {} {} {}",
            word(s * 4 + l),
            word(s * 4 + l + 1),
            word(s * 4 + l + 2),
            word(s * 4 + l + 3)
        )
    };
    let sections: Vec<Value> = (0..4)
        .map(|s| {
            let (id, kind) = if s == 2 {
                ("c".to_owned(), "chorus")
            } else {
                (format!("v{}", s + 1), "verse")
            };
            json!({
                "id": id,
                "type": kind,
                "slides": [[line(s, 0), line(s, 1)], [line(s, 2), line(s, 3)]],
            })
        })
        .collect();
    json!({
        "kind": "song",
        "title": format!("Soak song {n}"),
        "core": {"authors": [{"name": format!("Writer {}", n % 9)}], "ccli": format!("{}", 1000 + n)},
        "content": {"sections": sections},
    })
}

/// Records how long `work` took, and counts it.
struct Driver {
    core: CoreHandle,
    report: Report,
}

impl Driver {
    fn failed(&mut self, what: &str, error: &ApiError) {
        self.report.errors += 1;
        if self.report.first_errors.len() < 10 {
            self.report.first_errors.push(format!("{what}: {error}"));
        }
    }

    async fn send(
        &mut self,
        what: &str,
        command: impl Into<opal_api::Command>,
    ) -> Option<Vec<Event>> {
        self.report.commands += 1;
        match self.core.dispatch(command).await {
            Ok(receipt) => Some(receipt.events),
            Err(error) => {
                self.failed(what, &error);
                None
            }
        }
    }

    async fn slide(&mut self, forward: bool) {
        let started = Instant::now();
        let done = if forward {
            self.core.dispatch(NextSlide {}).await
        } else {
            self.core.dispatch(PreviousSlide {}).await
        };
        self.report.commands += 1;
        match done {
            Ok(_) => self
                .report
                .slide_ms
                .push(started.elapsed().as_secs_f64() * 1000.0),
            Err(error) => self.failed("live.next_slide", &error),
        }
    }
}

/// The service to go round: its entries and the library's songs.
struct Setup {
    songs: Vec<String>,
    entries: Vec<String>,
}

impl Driver {
    /// Makes the library, its songs and the service.
    async fn set_up(&mut self, library: &std::path::Path) -> Setup {
        self.send(
            "library.create",
            CreateLibrary {
                path: library.to_string_lossy().into_owned(),
                name: "Soak".into(),
            },
        )
        .await;
        let mut songs = Vec::new();
        for n in 0..60 {
            if let Some(events) = self
                .send("library.save_item", SaveItem { item: song(n) })
                .await
            {
                songs.extend(events.into_iter().find_map(|event| match event {
                    Event::LibraryItemAdded { id, .. } => Some(id),
                    _ => None,
                }));
            }
        }
        self.send(
            "service.new",
            NewService {
                title: Some("Soak service".into()),
                date: None,
            },
        )
        .await;
        for id in songs.iter().take(12) {
            self.send(
                "service.add",
                AddToService {
                    item: id.clone(),
                    variation: None,
                    at: None,
                    others: Vec::new(),
                },
            )
            .await;
        }
        let entries = match self.core.ask(GetServiceState {}).await {
            Ok(state) => state.service.map_or_else(Vec::new, |service| {
                service.entries.into_iter().map(|e| e.id).collect()
            }),
            Err(error) => {
                self.failed("service.state", &error);
                Vec::new()
            }
        };
        Setup { songs, entries }
    }

    /// One round: an entry goes live and is stepped through, with the
    /// other actions on their rounds.
    async fn round(&mut self, setup: &Setup, can_render: bool) {
        let round = self.report.rounds;
        #[allow(clippy::cast_possible_truncation, reason = "a small index")]
        let pick = |len: usize, step: usize| (round as usize * 7 + step) % len;
        let entry = setup.entries[pick(setup.entries.len(), 0)].clone();
        self.send("live.go_to_entry", GoToEntry { entry }).await;
        // A song is eight slides: forward through them, sometimes back one.
        for step in 0..9 {
            self.slide(!(step == 4 && round.is_multiple_of(3))).await;
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        if round.is_multiple_of(4) {
            let modes = [BlankMode::Black, BlankMode::Background, BlankMode::Logo];
            let mode = modes[pick(modes.len(), 1)];
            self.send("live.blank", Blank { mode }).await;
            self.send("live.unblank", Unblank {}).await;
        }
        if round.is_multiple_of(5) {
            self.send(
                "live.show_alert",
                ShowAlert {
                    text: "Parents of child 42, please come to the creche".into(),
                    seconds: None,
                    alert: None,
                    value: None,
                },
            )
            .await;
            self.send("live.hide_alert", HideAlert {}).await;
        }
        if round.is_multiple_of(3) {
            self.search(WORDS[pick(WORDS.len(), 2)]).await;
        }
        if round.is_multiple_of(10) && !setup.songs.is_empty() {
            let n = pick(setup.songs.len(), 3);
            let mut changed = song(n);
            changed["id"] = json!(setup.songs[n]);
            changed["title"] = json!(format!("Soak song {n} (changed)"));
            if self
                .send("library.save_item", SaveItem { item: changed })
                .await
                .is_some()
            {
                self.send("edit.undo", Undo {}).await;
            }
        }
        if round.is_multiple_of(25) {
            let preset = LayoutPreset::ALL[pick(LayoutPreset::ALL.len(), 4)];
            let preset = preset.name().to_owned();
            self.send("layout.apply_preset", ApplyLayoutPreset { preset })
                .await;
        }
        if can_render && round.is_multiple_of(2) {
            self.screenshot().await;
        }
        self.report.rounds += 1;
    }

    async fn search(&mut self, word: &str) {
        self.report.commands += 1;
        let search = self
            .core
            .ask(Search {
                query: word.into(),
                kinds: vec!["song".into()],
                types: Vec::new(),
                fields: Vec::new(),
                favourites: false,
                tags: Vec::new(),
                folder: None,
                subfolders: false,
                sort: SearchSort::Title,
                sort_field: None,
                descending: false,
                limit: Some(50),
                offset: 0,
            })
            .await;
        if let Err(error) = search {
            self.failed("library.search", &error);
        }
    }

    async fn screenshot(&mut self) {
        let shot = Instant::now();
        self.report.commands += 1;
        match self.core.ask(TakeScreenshot { output: None }).await {
            Ok(_) => self
                .report
                .screenshot_ms
                .push(shot.elapsed().as_secs_f64() * 1000.0),
            Err(error) => self.failed("output.screenshot", &error),
        }
    }
}

/// Runs the soak for `length`, making its library in `library` and keeping
/// the search index in `cache`.
pub async fn soak(length: Duration, library: PathBuf, cache: PathBuf) -> Report {
    let outputs = opal_output::HeadlessOutputs::new((1920, 1080));
    let can_render = outputs.can_render();
    let core = CoreBuilder::new()
        .library_cache_dir(&cache)
        .library_watching(false, Duration::from_millis(200))
        .output_port(std::sync::Arc::new(outputs.clone()))
        .spawn();
    tokio::spawn(outputs.run(core.clone()));
    let mut driver = Driver {
        core,
        report: Report::default(),
    };
    // The run's length counts from when the service is ready: making the
    // library can take a while on a slow disk.
    let setup = driver.set_up(&library).await;
    let started = Instant::now();
    driver.report.warmed = (length / 10).min(Duration::from_secs(60));
    let mut next_reading = Duration::ZERO;
    while started.elapsed() < length && !setup.entries.is_empty() {
        driver.round(&setup, can_render).await;
        if started.elapsed() >= next_reading {
            if let Some(stats) = memory_stats::memory_stats() {
                driver
                    .report
                    .memory
                    .push((started.elapsed(), stats.physical_mem));
            }
            next_reading = started.elapsed()
                + (length / 60).clamp(Duration::from_millis(250), Duration::from_secs(30));
        }
    }
    driver.report.ran = started.elapsed();
    driver.report
}

/// `opal-cli soak`.
pub fn run(args: &[String]) -> Result<(), String> {
    let mut minutes = 240.0_f64;
    let mut report_file = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--minutes" => {
                minutes = args
                    .next()
                    .and_then(|m| m.parse().ok())
                    .filter(|m: &f64| *m > 0.0)
                    .ok_or("--minutes needs a number of minutes")?;
            }
            "--report" => {
                report_file = Some(PathBuf::from(args.next().ok_or("--report needs a file")?));
            }
            other => return Err(format!("unknown option `{other}`\n\n{HELP}")),
        }
    }
    let dir = std::env::temp_dir().join(format!("opal-soak-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    println!("Soaking for {minutes} minutes…");
    let report = runtime.block_on(soak(
        Duration::from_secs_f64(minutes * 60.0),
        dir.join("Library"),
        dir.join("cache"),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let mut summary = report.summary();
    let problems = report.problems(Limits::default());
    if problems.is_empty() {
        summary.push_str("Passed.\n");
    } else {
        summary.push_str("Failed:\n");
        for problem in &problems {
            let _ = writeln!(summary, "  {problem}");
        }
    }
    print!("{summary}");
    if let Some(file) = report_file {
        std::fs::write(&file, &summary).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err("the soak test failed".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_and_growth() {
        assert!((percentile(&[1.0, 2.0, 3.0, 4.0, 100.0], 0.5) - 3.0).abs() < 1e-9);
        assert!((percentile(&[1.0, 2.0, 3.0], 1.0) - 3.0).abs() < 1e-9);
        let report = Report {
            warmed: Duration::from_secs(10),
            memory: (0_u32..20)
                .map(|i| {
                    (
                        Duration::from_secs(u64::from(i)),
                        (100 + i as usize) * 1_048_576,
                    )
                })
                .collect(),
            ..Report::default()
        };
        // Readings 10–12 against 17–19: 7 MB more.
        assert!((report.growth_mb().unwrap() - 7.0).abs() < 1e-9);
        assert_eq!(report.problems(Limits::default()), Vec::<String>::new());
        assert_eq!(
            report
                .problems(Limits {
                    growth_mb: 5.0,
                    slide_p99_ms: 50.0
                })
                .len(),
            1
        );
    }

    #[test]
    fn a_short_soak_runs_clean() {
        let dir = std::env::temp_dir().join(format!("opal-soak-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let report = runtime.block_on(soak(
            Duration::from_secs(6),
            dir.join("Library"),
            dir.join("cache"),
        ));
        let _ = std::fs::remove_dir_all(&dir);
        print!("{}", report.summary());
        assert!(report.rounds > 3, "it went round the service");
        assert_eq!(report.errors, 0, "{:?}", report.first_errors);
        assert_ne!(report.slide_ms.len(), 0);
    }
}
