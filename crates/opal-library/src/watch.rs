//! Watching a library folder for changes made outside Opal.
//!
//! The system's notifications arrive in bursts (a sync client writing a file
//! may cause several), so they are collected until the folder has been quiet
//! for a moment, or for at most [`MAX_WAIT`], and handed on as one
//! [`Batch`]. The batch only names paths: [`Library::refresh`] then looks at
//! each file's size, modification time and contents, so Opal's own writes,
//! which the library already knows about, never come back as changes.
//!
//! [`Library::refresh`]: crate::Library::refresh

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher as _};

/// How long the folder must be quiet before a batch is handed on, by
/// default.
pub const DEBOUNCE: Duration = Duration::from_millis(300);

/// The longest a batch waits while changes keep coming.
pub const MAX_WAIT: Duration = Duration::from_secs(2);

/// What changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Batch {
    /// These files or folders (absolute paths) may have changed.
    Paths(Vec<PathBuf>),
    /// The system lost track; anything may have changed. Rescan everything.
    Rescan,
}

/// Gathers the notifications of one burst.
#[derive(Debug, Default)]
struct Collector {
    paths: BTreeSet<PathBuf>,
    rescan: bool,
    /// Renames whose "from" half has arrived but not the "to" half. Windows
    /// reports a rename as two separate notifications, and a batch that
    /// ends between them would see a file vanish, then another appear,
    /// rather than one file move.
    unpaired: usize,
}

impl Collector {
    fn take(&mut self, event: notify::Result<notify::Event>) {
        use notify::EventKind::Modify;
        use notify::event::{ModifyKind::Name, RenameMode};
        match event {
            Ok(event) => {
                self.rescan |= event.need_rescan();
                match event.kind {
                    Modify(Name(RenameMode::From)) => self.unpaired += 1,
                    Modify(Name(RenameMode::To)) => {
                        self.unpaired = self.unpaired.saturating_sub(1);
                    }
                    _ => {}
                }
                self.paths.extend(event.paths);
            }
            Err(_) => self.rescan = true,
        }
    }

    /// Whether a rename has started but not finished.
    fn mid_rename(&self) -> bool {
        self.unpaired > 0
    }

    fn finish(self) -> Batch {
        if self.rescan {
            Batch::Rescan
        } else {
            Batch::Paths(self.paths.into_iter().collect())
        }
    }
}

/// Watches a folder until dropped.
pub struct Watcher {
    _inner: notify::RecommendedWatcher,
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watcher").finish_non_exhaustive()
    }
}

impl Watcher {
    /// Starts watching `root` and everything in it. `on_batch` is called on
    /// a thread of the watcher's own, once per quiet spell.
    pub fn start(
        root: &Path,
        debounce: Duration,
        mut on_batch: impl FnMut(Batch) + Send + 'static,
    ) -> notify::Result<Self> {
        let (sender, events) = mpsc::channel::<notify::Result<notify::Event>>();
        let mut inner = notify::recommended_watcher(move |event| {
            let _ = sender.send(event);
        })?;
        inner.watch(root, RecursiveMode::Recursive)?;
        std::thread::Builder::new()
            .name("opal-library-watch".into())
            .spawn(move || {
                // Ends when the watcher (and with it the sender) is dropped.
                while let Ok(first) = events.recv() {
                    let started = Instant::now();
                    let mut collector = Collector::default();
                    collector.take(first);
                    loop {
                        let left = MAX_WAIT.saturating_sub(started.elapsed());
                        if left.is_zero() {
                            break;
                        }
                        match events.recv_timeout(debounce.min(left)) {
                            Ok(event) => collector.take(event),
                            // A rename's second half may still be on its
                            // way: wait for it rather than call the file
                            // deleted.
                            Err(mpsc::RecvTimeoutError::Timeout) if collector.mid_rename() => {}
                            Err(mpsc::RecvTimeoutError::Timeout) => break,
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        }
                    }
                    on_batch(collector.finish());
                }
            })
            .map_err(notify::Error::io)?;
        Ok(Self { _inner: inner })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{ModifyKind, RenameMode};
    use notify::{Event, EventKind};

    fn rename(mode: RenameMode, path: &str) -> Event {
        Event::new(EventKind::Modify(ModifyKind::Name(mode))).add_path(PathBuf::from(path))
    }

    #[test]
    fn a_rename_is_mid_flight_until_its_second_half_arrives() {
        let mut collector = Collector::default();
        collector.take(Ok(rename(RenameMode::From, "media/snow.opal")));
        assert!(collector.mid_rename());
        collector.take(Ok(rename(RenameMode::To, "media/Moved/snow.opal")));
        assert!(!collector.mid_rename());
        assert_eq!(
            collector.finish(),
            Batch::Paths(vec![
                PathBuf::from("media/Moved/snow.opal"),
                PathBuf::from("media/snow.opal"),
            ])
        );
    }

    #[test]
    fn a_stray_second_half_does_not_count_below_zero() {
        let mut collector = Collector::default();
        collector.take(Ok(rename(RenameMode::To, "a.opal")));
        collector.take(Ok(rename(RenameMode::From, "b.opal")));
        assert!(collector.mid_rename());
    }

    #[test]
    fn an_error_means_rescan() {
        let mut collector = Collector::default();
        collector.take(Err(notify::Error::generic("lost")));
        assert_eq!(collector.finish(), Batch::Rescan);
    }
}
