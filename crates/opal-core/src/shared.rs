//! Shared libraries: what others changed since this computer last looked.
//!
//! When this computer last looked at each shared library is kept in its
//! app data, by library id, never in the library folder. The first time a
//! shared library is looked at, nothing counts as new. Opening a library,
//! or leaving it for another, counts as looking at it; so does What's new.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use opal_api::{Event, EventRecord, SharedChange, SharedCount, SharedLibraryChanges};
use opal_library::changes::Change;
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::actor::Message;
use crate::state::State;

/// How often shared libraries are counted again without being asked.
const EVERY: Duration = Duration::from_secs(120);

/// When this computer last looked at each shared library.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    /// Where the times are kept; none keeps them in memory only.
    file: Option<PathBuf>,
    /// Milliseconds since 1970, by library id.
    looks: Mutex<BTreeMap<String, u64>>,
}

impl Shared {
    pub(crate) fn new(file: Option<PathBuf>) -> Self {
        let looks = file
            .as_deref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            file,
            looks: Mutex::new(looks),
        }
    }

    /// Records now as when the library at `root` was looked at, if it is
    /// shared.
    pub(crate) fn mark(&self, root: &Path) {
        if let Some(manifest) = opal_library::read_manifest(root).filter(|m| m.shared) {
            self.set(&manifest.id.to_string(), SystemTime::now());
        }
    }

    fn set(&self, id: &str, at: SystemTime) {
        let millis = at.duration_since(UNIX_EPOCH).map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
        let mut looks = self
            .looks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        looks.insert(id.to_owned(), millis);
        if let Some(file) = &self.file {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(bytes) = serde_json::to_vec_pretty(&*looks) {
                let _ = std::fs::write(file, bytes);
            }
        }
    }

    fn looked(&self, id: &str) -> Option<SystemTime> {
        let looks = self
            .looks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        looks
            .get(id)
            .map(|millis| UNIX_EPOCH + Duration::from_millis(*millis))
    }

    /// What changed in each shared library in `known` that isn't `open`,
    /// leaving out what `me` saved. With `only`, that library alone.
    pub(crate) fn changes(
        &self,
        known: &[String],
        open: Option<&Path>,
        me: Option<&str>,
        only: Option<&str>,
    ) -> Vec<SharedLibraryChanges> {
        let mut found = Vec::new();
        for path in known {
            let root = Path::new(path);
            if only.is_some_and(|only| !crate::library::same_folder(Path::new(only), root))
                || open.is_some_and(|open| crate::library::same_folder(open, root))
            {
                continue;
            }
            let Some(manifest) = opal_library::read_manifest(root).filter(|m| m.shared) else {
                continue;
            };
            let id = manifest.id.to_string();
            let changes = if let Some(since) = self.looked(&id) {
                opal_library::changes::since(root, since, me)
                    .into_iter()
                    .map(row)
                    .collect()
            } else {
                // The first look: nothing counts as new.
                self.set(&id, SystemTime::now());
                Vec::new()
            };
            found.push(SharedLibraryChanges {
                path: path.clone(),
                name: manifest.name,
                changes,
            });
        }
        found
    }
}

fn row(change: opal_library::changes::SharedChange) -> SharedChange {
    let (kind, arrangement) = match change.change {
        Change::New => ("new", None),
        Change::Updated => ("updated", None),
        Change::Arrangement(name) => ("arrangement", Some(name)),
    };
    SharedChange {
        id: change.id.to_string(),
        title: change.title,
        kind: change.kind.as_str().to_owned(),
        change: kind.to_owned(),
        arrangement,
        by: change.by,
        when: change.when,
        size: change.size,
    }
}

/// The counts for the status bar.
pub(crate) fn counts(changes: &[SharedLibraryChanges]) -> Vec<SharedCount> {
    changes
        .iter()
        .map(|library| SharedCount {
            path: library.path.clone(),
            name: library.name.clone(),
            count: u32::try_from(library.changes.len()).unwrap_or(u32::MAX),
        })
        .collect()
}

/// Counts the shared libraries' changes now and then, and when a library
/// opens; marks libraries looked at as they are opened and left.
pub(crate) async fn run(
    shared: std::sync::Arc<Shared>,
    requests: mpsc::WeakSender<Message>,
    mut events: broadcast::Receiver<EventRecord>,
) {
    let mut open: Option<PathBuf> = None;
    // Nothing is said until there is a shared library to count.
    let mut last: Vec<SharedCount> = Vec::new();
    let mut every = tokio::time::interval(EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let recount = tokio::select! {
            event = events.recv() => match event {
                Ok(EventRecord { event: Event::LibraryOpened { root, .. }, .. }) => {
                    let root = PathBuf::from(root);
                    let left = open.replace(root.clone());
                    let shared = std::sync::Arc::clone(&shared);
                    let _ = tokio::task::spawn_blocking(move || {
                        if let Some(left) = left {
                            shared.mark(&left);
                        }
                        shared.mark(&root);
                    })
                    .await;
                    true
                }
                Ok(EventRecord {
                    event: Event::LibrariesChanged {} | Event::ContributorNameChanged { .. },
                    ..
                })
                | Err(broadcast::error::RecvError::Lagged(_)) => true,
                Ok(_) => false,
                Err(broadcast::error::RecvError::Closed) => return,
            },
            _ = every.tick() => true,
        };
        if !recount {
            continue;
        }
        let Some(sender) = requests.upgrade() else {
            return;
        };
        let (reply, settings) = oneshot::channel();
        let read = Message::Read(Box::new(move |state: &State| {
            let settings = state.settings();
            let _ = reply.send((settings.libraries, settings.contributor_name));
        }));
        if sender.send(read).await.is_err() {
            return;
        }
        let Ok((known, me)) = settings.await else {
            return;
        };
        let shared = std::sync::Arc::clone(&shared);
        let at = open.clone();
        let Ok(counted) = tokio::task::spawn_blocking(move || {
            counts(&shared.changes(&known, at.as_deref(), me.as_deref(), None))
        })
        .await
        else {
            continue;
        };
        if last != counted {
            last.clone_from(&counted);
            let event = Event::SharedChangesCounted { libraries: counted };
            let _ = sender.send(Message::Announce(vec![event])).await;
        }
    }
}
