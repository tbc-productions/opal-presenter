//! The index of the library's files by hash.
//!
//! Pictures, video, sound, presentations and fonts keep their own names in
//! the library, and items name them by the BLAKE3 hash of their contents.
//! This index records each file's path, size, change time and hash, so a
//! file can be found by its hash wherever it is, and a file added twice is
//! stored once. It lives in the app's cache (`<cache>/libraries/<library
//! id>/files.json`), never in the library.
//!
//! Opening a library looks at every file's size and change time at once,
//! and hashes the new and changed ones on a thread of their own: the
//! library is usable meanwhile. Until that is done, a new file is compared
//! only with files of the same size.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

use serde::{Deserialize, Serialize};

use crate::bibles::BIBLES_DIR;
use crate::fsio::{self, Stamp, TEMP_SUFFIX, absolute, relative};

/// The index file's name inside a library's cache folder.
pub const INDEX_FILE: &str = "files.json";

/// The index file's layout. Changing what it holds means changing this.
const VERSION: u32 = 1;

/// What the index knows of one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Known {
    pub size: u64,
    #[serde(rename = "mtime")]
    pub mtime_ns: i64,
    pub blake3: String,
}

impl Known {
    fn matches(&self, stamp: Stamp) -> bool {
        self.size == stamp.size && self.mtime_ns == stamp.mtime_ns
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    root: PathBuf,
    files: BTreeMap<String, Known>,
}

#[derive(Default)]
struct State {
    files: BTreeMap<String, Known>,
    /// Files still to hash, with their size and change time.
    pending: VecDeque<(String, Stamp)>,
    /// Whether every file has been hashed.
    ready: bool,
    /// Whether `files` changed since it was saved.
    dirty: bool,
}

struct Shared {
    state: Mutex<State>,
    done: Condvar,
}

/// What to do once every file is hashed (fix up where files are known to
/// be). Given the library folder and every file, as (path, hash).
pub(crate) type OnReady = Box<dyn FnOnce(&Path, &[(String, String)]) + Send>;

/// The index of a library's files by hash.
pub(crate) struct HashIndex {
    root: PathBuf,
    file: Option<PathBuf>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for HashIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HashIndex")
            .field("root", &self.root)
            .field("ready", &self.is_ready())
            .finish_non_exhaustive()
    }
}

/// Whether a library-relative path is a file the index keeps: not hidden,
/// not an item or the manifest, not a Bible, not a temporary file.
pub(crate) fn is_indexed(relative: &str) -> bool {
    if fsio::is_hidden(relative) || relative.ends_with(TEMP_SUFFIX) {
        return false;
    }
    let lower = relative.to_lowercase();
    let extension = Path::new(relative)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    !(extension.eq_ignore_ascii_case("opal")
        || extension.eq_ignore_ascii_case("opal-bible")
        || lower == opal_model::manifest::MANIFEST_FILE_NAME
        || lower.starts_with(&format!("{BIBLES_DIR}/"))
        || lower.starts_with("services/"))
}

/// The BLAKE3 hash of a file's contents, read in pieces.
pub(crate) fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(fs::File::open(path)?)?;
    Ok(hasher.finalize().to_hex().to_string())
}

impl HashIndex {
    /// Opens the index of the library at `root`, kept in `cache_dir`
    /// (`None`: kept in memory only). Looks at every file's size and change
    /// time now; hashes new and changed files on a thread of their own and
    /// calls `on_ready` when done (at once if nothing needed hashing).
    pub(crate) fn open(root: &Path, cache_dir: Option<&Path>, on_ready: OnReady) -> Self {
        let file = cache_dir.map(|dir| dir.join(INDEX_FILE));
        let saved = file
            .as_ref()
            .and_then(|file| fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            .filter(|saved| saved.version == VERSION && saved.root == root)
            .map_or_else(BTreeMap::new, |saved| saved.files);
        let mut found = Vec::new();
        walk(root, root, &mut found);
        let mut state = State::default();
        for (rel, stamp) in found {
            match saved.get(&rel) {
                Some(known) if known.matches(stamp) => {
                    state.files.insert(rel, known.clone());
                }
                _ => state.pending.push_back((rel, stamp)),
            }
        }
        state.dirty = state.files.len() != saved.len() || !state.pending.is_empty();
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            done: Condvar::new(),
        });
        let index = Self {
            root: root.to_owned(),
            file,
            shared,
        };
        let shared = Arc::clone(&index.shared);
        let root = root.to_owned();
        let file = index.file.clone();
        let work = move || {
            hash_pending(&root, &shared);
            let files = {
                let mut state = lock(&shared);
                state.ready = true;
                shared.done.notify_all();
                save(&root, file.as_deref(), &mut state);
                state
                    .files
                    .iter()
                    .map(|(path, known)| (path.clone(), known.blake3.clone()))
                    .collect::<Vec<_>>()
            };
            on_ready(&root, &files);
        };
        if lock(&index.shared).pending.is_empty() {
            work();
        } else if thread::Builder::new()
            .name("opal-library-hashes".into())
            .spawn(work)
            .is_err()
        {
            // No thread: everything waits on the same-size comparison.
        }
        index
    }

    /// Whether every file has been hashed.
    pub(crate) fn is_ready(&self) -> bool {
        lock(&self.shared).ready
    }

    /// Waits until every file has been hashed.
    pub(crate) fn wait(&self) {
        let mut state = lock(&self.shared);
        while !state.ready {
            state = self
                .shared
                .done
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The hash of the file at `rel`, hashing it now if the index has no
    /// hash for it as it is. `None` if it is not a file.
    pub(crate) fn hash_at(&self, rel: &str) -> Option<String> {
        let full = absolute(&self.root, rel);
        let metadata = fs::metadata(&full).ok().filter(fs::Metadata::is_file)?;
        let stamp = Stamp::of(&metadata);
        if let Some(known) = lock(&self.shared).files.get(rel)
            && known.matches(stamp)
        {
            return Some(known.blake3.clone());
        }
        let hash = hash_file(&full).ok()?;
        self.record_stamped(rel, stamp, &hash);
        Some(hash)
    }

    /// A file in the library with `hash`, if one is known (and still there
    /// as it was hashed). Before every file is hashed, files of `size` are
    /// hashed now to compare.
    pub(crate) fn find(&self, hash: &str, size: Option<u64>) -> Option<String> {
        loop {
            let candidates: Vec<(String, Known)> = lock(&self.shared)
                .files
                .iter()
                .filter(|(_, known)| known.blake3 == hash)
                .map(|(path, known)| (path.clone(), known.clone()))
                .collect();
            let mut stale = false;
            for (path, known) in candidates {
                match fs::metadata(absolute(&self.root, &path)) {
                    Ok(metadata) if metadata.is_file() && known.matches(Stamp::of(&metadata)) => {
                        return Some(path);
                    }
                    _ => stale = true,
                }
            }
            if stale {
                // Forget what moved or changed and look again.
                self.refresh_stale(hash);
                if lock(&self.shared)
                    .files
                    .values()
                    .any(|known| known.blake3 == hash)
                {
                    continue;
                }
            }
            break;
        }
        let size = size?;
        // Not every file is hashed yet: hash those of the same size now.
        loop {
            let next = {
                let mut state = lock(&self.shared);
                let at = state.pending.iter().position(|(_, s)| s.size == size)?;
                state.pending.remove(at)
            };
            let (rel, stamp) = next?;
            if let Ok(found) = hash_file(&absolute(&self.root, &rel)) {
                self.record_stamped(&rel, stamp, &found);
                if found == hash {
                    return Some(rel);
                }
            }
        }
    }

    /// Re-reads the stamps of the files known to have `hash`, hashing again
    /// any that changed and forgetting any that went.
    fn refresh_stale(&self, hash: &str) {
        let paths: Vec<String> = lock(&self.shared)
            .files
            .iter()
            .filter(|(_, known)| known.blake3 == hash)
            .map(|(path, _)| path.clone())
            .collect();
        for path in paths {
            if self.hash_at(&path).is_none() {
                self.forget(&path);
            }
        }
    }

    /// Records that the file at `rel` (as it is now) has `hash`.
    pub(crate) fn record(&self, rel: &str, hash: &str) {
        if let Ok(metadata) = fs::metadata(absolute(&self.root, rel)) {
            self.record_stamped(rel, Stamp::of(&metadata), hash);
        }
    }

    fn record_stamped(&self, rel: &str, stamp: Stamp, hash: &str) {
        let mut state = lock(&self.shared);
        state.pending.retain(|(path, _)| path != rel);
        state.files.insert(
            rel.to_owned(),
            Known {
                size: stamp.size,
                mtime_ns: stamp.mtime_ns,
                blake3: hash.to_owned(),
            },
        );
        state.dirty = true;
    }

    /// Forgets the file at `rel`.
    pub(crate) fn forget(&self, rel: &str) {
        let mut state = lock(&self.shared);
        state.pending.retain(|(path, _)| path != rel);
        if state.files.remove(rel).is_some() {
            state.dirty = true;
        }
    }

    /// Takes in a file or folder renamed from `from` to `to`.
    pub(crate) fn renamed(&self, from: &str, to: &str) {
        let mut state = lock(&self.shared);
        let prefix = format!("{from}/");
        let moved: Vec<String> = state
            .files
            .keys()
            .filter(|path| *path == from || path.starts_with(&prefix))
            .cloned()
            .collect();
        for old in moved {
            if let Some(known) = state.files.remove(&old) {
                let new = format!("{to}{}", &old[from.len()..]);
                state.files.insert(new, known);
            }
        }
        for (path, _) in &mut state.pending {
            if *path == from || path.starts_with(&prefix) {
                *path = format!("{to}{}", &path[from.len()..]);
            }
        }
        state.dirty = true;
    }

    /// Every file hashed so far, as (path, hash, change time).
    pub(crate) fn files(&self) -> Vec<(String, String, i64)> {
        lock(&self.shared)
            .files
            .iter()
            .map(|(path, known)| (path.clone(), known.blake3.clone(), known.mtime_ns))
            .collect()
    }

    /// Writes the index to the cache, if it changed.
    pub(crate) fn save(&self) {
        let mut state = lock(&self.shared);
        save(&self.root, self.file.as_deref(), &mut state);
    }
}

impl Drop for HashIndex {
    fn drop(&mut self) {
        self.save();
    }
}

fn lock(shared: &Shared) -> MutexGuard<'_, State> {
    shared.state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn save(root: &Path, file: Option<&Path>, state: &mut State) {
    let Some(file) = file else {
        return;
    };
    if !state.dirty {
        return;
    }
    let saved = Saved {
        version: VERSION,
        root: root.to_owned(),
        files: state.files.clone(),
    };
    if let Ok(bytes) = serde_json::to_vec(&saved)
        && fsio::write_atomic(file, &bytes).is_ok()
    {
        state.dirty = false;
    }
}

/// Hashes the files waiting, one at a time, so the library can take its
/// own turn at the list between them.
fn hash_pending(root: &Path, shared: &Shared) {
    loop {
        let next = lock(shared).pending.pop_front();
        let Some((rel, stamp)) = next else {
            return;
        };
        if let Ok(hash) = hash_file(&absolute(root, &rel)) {
            let mut state = lock(shared);
            state.files.insert(
                rel,
                Known {
                    size: stamp.size,
                    mtime_ns: stamp.mtime_ns,
                    blake3: hash,
                },
            );
            state.dirty = true;
        }
    }
}

/// Every indexed file under `dir`, with its size and change time.
fn walk(root: &Path, dir: &Path, found: &mut Vec<(String, Stamp)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if entry
            .file_name()
            .to_str()
            .is_none_or(|n| n.starts_with('.'))
        {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            walk(root, &path, found);
        } else if let Some(rel) = relative(root, &path)
            && is_indexed(&rel)
            && let Ok(metadata) = fs::metadata(&path)
            && metadata.is_file()
        {
            found.push((rel, Stamp::of(&metadata)));
        }
    }
}
