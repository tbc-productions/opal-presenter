//! Performance budgets: how long the things operators feel take, against
//! limits Opal must stay within. Everything library-side goes through the
//! core, as the interface's commands do.
//!
//! - Saving a song.
//! - Opening a large library: with its search index (an ordinary start)
//!   and without (a new computer, or a deleted cache).
//! - Searching it as someone types.
//! - Drawing a new slide at 4K (skipped without a GPU). This includes
//!   reading the picture back from the GPU, which outputs don't do, so it
//!   is an upper bound.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use opal_api::{CreateLibrary, OpenLibrary, SaveItem, Search, SearchSort};
use opal_core::{CoreBuilder, CoreHandle};
use serde_json::json;

pub const HELP: &str = "  opal-cli budgets [--songs N] [--media DIR] [--keep DIR]
                                                  time saving, opening, searching
                                                  and 4K drawing against Opal's
                                                  performance budgets; --media
                                                  adds DIR's pictures and videos
                                                  too, and --keep leaves the
                                                  library in DIR afterwards
";

/// A measurement and its limit.
#[derive(Debug, Clone)]
pub struct Budget {
    /// What was timed.
    pub what: String,
    /// How long it took, in milliseconds (the median, or the slowest of 99
    /// in 100, as `what` says).
    pub took_ms: f64,
    /// The limit, in milliseconds.
    pub limit_ms: f64,
}

impl Budget {
    fn within(&self) -> bool {
        self.took_ms <= self.limit_ms
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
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

const WORDS: &[&str] = &[
    "morning", "light", "river", "mountain", "grace", "song", "field", "harvest", "shepherd",
    "valley", "evening", "star", "stone", "garden", "rain", "bread", "door", "path", "fire",
    "wind", "sea", "home", "hope", "joy", "peace", "praise", "rest", "rock", "shield", "voice",
];

/// A made-up song of six slides, the same every run.
fn song(n: usize) -> serde_json::Value {
    let word = |i: usize| WORDS[(n * 11 + i * 7) % WORDS.len()];
    let slide = |s: usize| {
        json!([
            format!(
                "The {} of the {} and the {}",
                word(s),
                word(s + 1),
                word(s + 2)
            ),
            format!("{} upon the {} {}", word(s + 3), word(s + 4), word(s + 5)),
        ])
    };
    json!({
        "kind": "song",
        "title": format!("{} {} {n}", word(0), word(1)),
        "core": {"authors": [{"name": format!("Writer {}", n % 40)}], "ccli": (10_000 + n).to_string()},
        "content": {"sections": [
            {"id": "v1", "type": "verse", "slides": [slide(1), slide(2)]},
            {"id": "c", "type": "chorus", "slides": [slide(3), slide(4)]},
            {"id": "v2", "type": "verse", "slides": [slide(5), slide(6)]},
        ]},
    })
}

/// The Songs tab with nothing typed: every song in one list, as the
/// library shows it (no pages). The median of five.
async fn listing(core: &CoreHandle, songs: usize) -> Result<Budget, String> {
    let mut listings = Vec::new();
    for _ in 0..5 {
        let started = Instant::now();
        let results = core.ask(every_song()).await.map_err(|e| e.to_string())?;
        listings.push(ms(started.elapsed()));
        if results.hits.len() != songs {
            return Err(format!(
                "listing every song found {} of {songs}",
                results.hits.len()
            ));
        }
    }
    Ok(Budget {
        what: format!("Listing all {songs} songs (median)"),
        took_ms: percentile(&listings, 0.5),
        limit_ms: 250.0,
    })
}

/// The Songs tab's search with nothing typed: every song, by title.
fn every_song() -> Search {
    Search {
        query: String::new(),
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
        limit: Some(usize::MAX),
        offset: 0,
    }
}

/// Adds every file in `folder` to the library, a hundred at a time.
async fn add_media(core: &CoreHandle, folder: &Path) -> Result<(), String> {
    let mut paths: Vec<String> = std::fs::read_dir(folder)
        .map_err(|e| format!("{}: {e}", folder.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path().to_string_lossy().into_owned())
        .collect();
    paths.sort();
    for chunk in paths.chunks(100) {
        core.dispatch(opal_api::AddMedia {
            paths: chunk.to_vec(),
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn core_for(cache: &Path) -> CoreHandle {
    CoreBuilder::new()
        .library_cache_dir(cache)
        .library_watching(false, Duration::from_millis(200))
        .spawn()
}

/// Measures every budget with a library of `songs` songs (and the files in
/// `media`, if any), made in `dir`.
pub async fn measure(
    songs: usize,
    media: Option<&Path>,
    dir: &Path,
) -> Result<Vec<Budget>, String> {
    let library = dir.join("Library");
    let mut budgets = Vec::new();

    let core = core_for(&dir.join("cache"));
    core.dispatch(CreateLibrary {
        path: library.to_string_lossy().into_owned(),
        name: "Budgets".into(),
    })
    .await
    .map_err(|e| e.to_string())?;
    let mut saves = Vec::with_capacity(songs);
    for n in 0..songs {
        let started = Instant::now();
        core.dispatch(SaveItem { item: song(n) })
            .await
            .map_err(|e| e.to_string())?;
        saves.push(ms(started.elapsed()));
    }
    if let Some(media) = media {
        add_media(&core, media).await?;
    }
    budgets.push(Budget {
        what: "Saving a song (median)".into(),
        took_ms: percentile(&saves, 0.5),
        limit_ms: 20.0,
    });
    drop(core);

    // An ordinary start: the search index is there. Files written in the
    // last few seconds are always read again (their times are too coarse
    // to trust yet), so wait as a real next start would.
    tokio::time::sleep(Duration::from_millis(3_500)).await;
    let core = core_for(&dir.join("cache"));
    let started = Instant::now();
    core.dispatch(OpenLibrary {
        path: library.to_string_lossy().into_owned(),
    })
    .await
    .map_err(|e| e.to_string())?;
    budgets.push(Budget {
        what: format!("Opening {songs} songs with the search index"),
        took_ms: ms(started.elapsed()),
        limit_ms: 500.0,
    });

    // Searching as someone types: each prefix of a few words.
    let mut searches = Vec::new();
    for word in WORDS.iter().take(10) {
        for end in 1..=word.len() {
            let started = Instant::now();
            core.ask(Search {
                query: word[..end].to_owned(),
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
                limit: Some(100),
                offset: 0,
            })
            .await
            .map_err(|e| e.to_string())?;
            searches.push(ms(started.elapsed()));
        }
    }
    budgets.push(Budget {
        what: format!("Searching {songs} songs as someone types (99 in 100)"),
        took_ms: percentile(&searches, 0.99),
        limit_ms: 50.0,
    });

    budgets.push(listing(&core, songs).await?);
    drop(core);

    // A new computer: no search index yet.
    let core = core_for(&dir.join("fresh-cache"));
    let started = Instant::now();
    core.dispatch(OpenLibrary {
        path: library.to_string_lossy().into_owned(),
    })
    .await
    .map_err(|e| e.to_string())?;
    budgets.push(Budget {
        what: format!("Opening {songs} songs without a search index"),
        took_ms: ms(started.elapsed()),
        limit_ms: 20_000.0,
    });
    drop(core);

    if let Some(budget) = drawing() {
        budgets.push(budget);
    }
    Ok(budgets)
}

/// Drawing new slides at 4K, or `None` without a GPU.
fn drawing() -> Option<Budget> {
    let mut renderer = opal_render::HeadlessRenderer::new().ok()?;
    let mut times = Vec::new();
    for n in 0..12 {
        // A new slide each time, so nothing comes from the cache.
        let text = format!(
            "Great is thy faithfulness, O God my Father {n}\nThere is no shadow of turning with thee"
        );
        let slide = opal_render::Slide::from_text(&text);
        let started = Instant::now();
        renderer.render_slide(&slide, 3840, 2160).ok()?;
        times.push(ms(started.elapsed()));
    }
    // The first draws set up the GPU's pipelines; a running output has
    // done that long before.
    Some(Budget {
        what: "Drawing a new slide at 4K, with read-back (median)".into(),
        took_ms: percentile(&times[2..], 0.5),
        limit_ms: 150.0,
    })
}

/// The table, for people.
#[must_use]
pub fn table(budgets: &[Budget]) -> String {
    let mut out = String::new();
    for budget in budgets {
        let _ = writeln!(
            out,
            "{} {:<58} {:>9.1} ms  (limit {} ms)",
            if budget.within() { "ok  " } else { "OVER" },
            budget.what,
            budget.took_ms,
            budget.limit_ms
        );
    }
    out
}

/// `opal-cli budgets`.
pub fn run(args: &[String]) -> Result<(), String> {
    let mut songs = 2_000;
    let mut media = None;
    let mut keep = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--songs" => {
                songs = args
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|n| *n > 0)
                    .ok_or("--songs needs a number of songs")?;
            }
            "--media" => media = Some(PathBuf::from(args.next().ok_or("--media needs a folder")?)),
            "--keep" => keep = Some(PathBuf::from(args.next().ok_or("--keep needs a folder")?)),
            other => return Err(format!("unknown option `{other}`\n\n{HELP}")),
        }
    }
    let dir: PathBuf = keep.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("opal-budgets-{}", std::process::id()))
    });
    let _ = std::fs::remove_dir_all(&dir);
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    println!("Timing Opal with {songs} songs…");
    let measured = runtime.block_on(measure(songs, media.as_deref(), &dir));
    if keep.is_some() {
        println!("The library is in {}", dir.join("Library").display());
    } else {
        let _ = std::fs::remove_dir_all(&dir);
    }
    let budgets = measured?;
    print!("{}", table(&budgets));
    if budgets.iter().all(Budget::within) {
        println!("Within every budget.");
        Ok(())
    } else {
        Err("some budgets were exceeded".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_every_budget() {
        let dir = std::env::temp_dir().join(format!("opal-budgets-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let budgets = runtime.block_on(measure(40, None, &dir)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        print!("{}", table(&budgets));
        // Debug builds on busy CI machines are slow, so only the shape is
        // checked here; `opal-cli budgets` in release checks the limits.
        assert!(budgets.len() >= 4);
        assert!(budgets.iter().all(|b| b.took_ms >= 0.0));
    }
}
