//! The CCLI usage log: which songs with a CCLI number were shown, and on
//! which days, for the church's CCLI licence report.
//!
//! Each time a song with a CCLI number goes live, a line is added to a log
//! in this computer's data folder (JSON, one entry per line), at most once
//! per song per day: a song sung twice in one service, or rehearsed and
//! then sung, is one use. The log stays on this computer, as the licence
//! number does; it never goes in a library.
//!
//! `ccli.usage_report` adds the log up for a range of days, and
//! `ccli.export_usage` writes that as a CSV file.

use std::collections::{BTreeMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use opal_model::Body;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::items::DeckItem;

/// One use of a song.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Use {
    /// The day, `YYYY-MM-DD`, in this computer's time zone.
    pub date: String,
    /// The song's item id.
    pub item: String,
    pub title: String,
    pub ccli: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub copyright: Option<String>,
}

/// Today, in this computer's time zone.
pub(crate) fn today() -> String {
    jiff::ZonedDateTime::now().date().to_string()
}

/// The use to log for a live item: a song with a CCLI number.
fn use_of(item: &DeckItem, date: &str) -> Option<Use> {
    let item = item.as_ref()?;
    let Body::Song { core, .. } = &item.item.body else {
        return None;
    };
    let ccli = core
        .ccli
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())?;
    Some(Use {
        date: date.to_owned(),
        item: item.item.id.to_string(),
        title: item.item.title.clone(),
        ccli: ccli.to_owned(),
        authors: core.authors.iter().map(|a| a.name.clone()).collect(),
        copyright: core.copyright.clone(),
    })
}

/// Every use in the log at `path`, skipping lines that can't be read.
pub(crate) fn read(path: &Path) -> Vec<Use> {
    std::fs::read_to_string(path).map_or_else(
        |_| Vec::new(),
        |text| {
            text.lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect()
        },
    )
}

fn append(path: &Path, entry: &Use) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut line = serde_json::to_string(entry).map_err(std::io::Error::other)?;
    line.push('\n');
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(line.as_bytes())
}

/// Removes the log's entries for days before `before` (`YYYY-MM-DD`).
pub(crate) fn forget_before(path: &Path, before: &str) -> std::io::Result<()> {
    let kept: Vec<Use> = read(path)
        .into_iter()
        .filter(|entry| entry.date.as_str() >= before)
        .collect();
    let mut text = String::new();
    for entry in &kept {
        text.push_str(&serde_json::to_string(entry).map_err(std::io::Error::other)?);
        text.push('\n');
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

/// Logs each song with a CCLI number as it goes live, while `on` says so.
/// Stops when the core stops. `date` says what day it is (the clock, in
/// the app).
pub(crate) async fn follow(
    path: PathBuf,
    mut live: watch::Receiver<DeckItem>,
    on: std::sync::Arc<std::sync::atomic::AtomicBool>,
    date: impl Fn() -> String + Send + 'static,
) {
    let mut logged: HashSet<(String, String)> = {
        let path = path.clone();
        tokio::task::spawn_blocking(move || {
            read(&path)
                .into_iter()
                .map(|entry| (entry.date, entry.item))
                .collect()
        })
        .await
        .unwrap_or_default()
    };
    while live.changed().await.is_ok() {
        let entry = use_of(&live.borrow_and_update(), &date());
        if !on.load(std::sync::atomic::Ordering::Relaxed) {
            continue;
        }
        let Some(entry) = entry else { continue };
        if !logged.insert((entry.date.clone(), entry.item.clone())) {
            continue;
        }
        let path = path.clone();
        let written = tokio::task::spawn_blocking(move || append(&path, &entry)).await;
        if let Ok(Err(error)) = written {
            eprintln!("[opal-core] the CCLI usage log could not be written: {error}");
        }
    }
}

/// A song's uses in a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tally {
    pub title: String,
    pub ccli: String,
    pub authors: Vec<String>,
    pub copyright: Option<String>,
    /// On how many days it was shown.
    pub times: usize,
    /// The last day it was shown.
    pub last: String,
}

/// Adds up the uses from `from` to `to` (inclusive, `YYYY-MM-DD`; either
/// may be open), one row per CCLI number, by title.
pub(crate) fn tally(uses: &[Use], from: Option<&str>, to: Option<&str>) -> Vec<Tally> {
    let mut songs: BTreeMap<String, Tally> = BTreeMap::new();
    let mut days: HashSet<(&str, &str)> = HashSet::new();
    for entry in uses {
        let date = entry.date.as_str();
        if from.is_some_and(|from| date < from) || to.is_some_and(|to| date > to) {
            continue;
        }
        if !days.insert((date, entry.ccli.as_str())) {
            continue;
        }
        let tally = songs.entry(entry.ccli.clone()).or_insert_with(|| Tally {
            title: entry.title.clone(),
            ccli: entry.ccli.clone(),
            authors: entry.authors.clone(),
            copyright: entry.copyright.clone(),
            times: 0,
            last: String::new(),
        });
        tally.times += 1;
        if date >= tally.last.as_str() {
            // The latest use has the song as it is now.
            date.clone_into(&mut tally.last);
            tally.title.clone_from(&entry.title);
            tally.authors.clone_from(&entry.authors);
            tally.copyright.clone_from(&entry.copyright);
        }
    }
    let mut rows: Vec<Tally> = songs.into_values().collect();
    rows.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.ccli.cmp(&b.ccli))
    });
    rows
}

/// Puts the operator's counts in place of the log's (by CCLI number), and
/// leaves out the songs given 0.
pub(crate) fn correct(report: &mut opal_api::CcliUsage, times: &[opal_api::CcliTimes]) {
    for song in &mut report.songs {
        if let Some(given) = times.iter().find(|t| t.ccli == song.ccli) {
            song.times = given.times;
        }
    }
    report.songs.retain(|song| song.times > 0);
}

/// A report from `ccli.usage_report` as CSV.
pub(crate) fn csv_of(report: &opal_api::CcliUsage) -> String {
    let rows: Vec<Tally> = report
        .songs
        .iter()
        .map(|song| Tally {
            title: song.title.clone(),
            ccli: song.ccli.clone(),
            authors: song.authors.clone(),
            copyright: song.copyright.clone(),
            times: song.times,
            last: song.last.clone(),
        })
        .collect();
    csv(&rows)
}

/// A report as CSV, with a heading row.
pub(crate) fn csv(rows: &[Tally]) -> String {
    fn field(text: &str) -> String {
        if text.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text.to_owned()
        }
    }
    let mut out = String::from("Title,CCLI song number,Authors,Copyright,Times used,Last used\r\n");
    for row in rows {
        let line = [
            field(&row.title),
            field(&row.ccli),
            field(&row.authors.join("; ")),
            field(row.copyright.as_deref().unwrap_or_default()),
            row.times.to_string(),
            row.last.clone(),
        ]
        .join(",");
        out.push_str(&line);
        out.push_str("\r\n");
    }
    out
}

/// Whether `date` is a day written `YYYY-MM-DD`.
pub(crate) fn is_date(date: &str) -> bool {
    date.parse::<jiff::civil::Date>().is_ok() && date.len() == 10
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(date: &str, item: &str, title: &str, ccli: &str) -> Use {
        Use {
            date: date.into(),
            item: item.into(),
            title: title.into(),
            ccli: ccli.into(),
            authors: vec!["John Newton".into()],
            copyright: Some("Public domain, \"arr.\" 2026".into()),
        }
    }

    #[test]
    fn tallies_days_per_song_in_range() {
        let uses = [
            entry("2026-11-01", "a", "Amazing Grace", "22025"),
            // A second copy of the same song the same day is one use.
            entry("2026-11-01", "b", "Amazing Grace (copy)", "22025"),
            entry("2026-11-08", "a", "Amazing Grace", "22025"),
            entry("2026-11-08", "c", "Be Thou My Vision", "30639"),
            entry("2026-12-01", "c", "Be Thou My Vision", "30639"),
        ];
        let rows = tally(&uses, Some("2026-11-01"), Some("2026-11-30"));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Amazing Grace");
        assert_eq!(rows[0].times, 2);
        assert_eq!(rows[0].last, "2026-11-08");
        assert_eq!(rows[1].times, 1);
        assert_eq!(tally(&uses, None, None)[1].times, 2);
    }

    #[test]
    fn writes_csv_with_quoting() {
        let rows = tally(
            &[entry("2026-11-01", "a", "Holy, Holy, Holy", "1156")],
            None,
            None,
        );
        assert_eq!(
            csv(&rows),
            "Title,CCLI song number,Authors,Copyright,Times used,Last used\r\n\
             \"Holy, Holy, Holy\",1156,John Newton,\"Public domain, \"\"arr.\"\" 2026\",1,2026-11-01\r\n"
        );
    }

    #[test]
    fn reads_and_appends_the_log() {
        let dir = std::env::temp_dir().join(format!("opal-usage-{}", std::process::id()));
        let path = dir.join("ccli-usage.jsonl");
        let _ = std::fs::remove_file(&path);
        append(&path, &entry("2026-11-01", "a", "Amazing Grace", "22025")).unwrap();
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"not json\n")
            .unwrap();
        append(&path, &entry("2026-11-08", "a", "Amazing Grace", "22025")).unwrap();
        assert_eq!(read(&path).len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn checks_dates() {
        assert!(is_date("2026-11-30"));
        assert!(!is_date("2026-13-01"));
        assert!(!is_date("30/11/2026"));
    }
}

#[cfg(test)]
mod correct_tests {
    use super::correct;

    #[test]
    fn counts_given_replace_the_logs_and_zero_leaves_a_song_out() {
        let song = |ccli: &str, times| opal_api::CcliSongUsage {
            title: ccli.into(),
            ccli: ccli.into(),
            times,
            ..Default::default()
        };
        let mut report = opal_api::CcliUsage {
            songs: vec![song("1", 2), song("2", 3), song("3", 1)],
            ..Default::default()
        };
        correct(
            &mut report,
            &[
                opal_api::CcliTimes {
                    ccli: "1".into(),
                    times: 5,
                },
                opal_api::CcliTimes {
                    ccli: "2".into(),
                    times: 0,
                },
            ],
        );
        let left: Vec<(String, usize)> = report
            .songs
            .iter()
            .map(|s| (s.ccli.clone(), s.times))
            .collect();
        assert_eq!(left, vec![("1".into(), 5), ("3".into(), 1)]);
    }
}
