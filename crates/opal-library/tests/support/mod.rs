//! Shared helpers for the library's tests.

#![allow(dead_code, reason = "each test file uses some of these")]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use opal_library::{Library, Options};
use opal_model::{Body, Item, ItemId, LyricContent, Section, SectionType, SongCore, text::Line};

/// A folder that is deleted when dropped.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "opal-library-test-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(opal_model::real_path::real_path(&dir).unwrap())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A clock tests can move forward.
#[derive(Clone)]
pub struct TestClock(Arc<Mutex<SystemTime>>);

impl TestClock {
    pub fn new() -> Self {
        // 2026-11-29T10:00:00Z
        Self(Arc::new(Mutex::new(
            SystemTime::UNIX_EPOCH + Duration::from_hours(498_874),
        )))
    }

    pub fn advance(&self, by: Duration) {
        *self.0.lock().unwrap() += by;
    }

    /// The time the library sees now.
    pub fn now(&self) -> SystemTime {
        *self.0.lock().unwrap()
    }

    pub fn options(&self, cache: &Path) -> Options {
        let clock = self.0.clone();
        Options::new(cache).with_clock(Arc::new(move || *clock.lock().unwrap()))
    }
}

/// A library folder and a cache folder, both temporary.
pub struct Fixture {
    pub dir: TempDir,
    pub cache: TempDir,
    pub clock: TestClock,
}

impl Fixture {
    pub fn new(name: &str) -> Self {
        Self {
            dir: TempDir::new(name),
            cache: TempDir::new(&format!("{name}-cache")),
            clock: TestClock::new(),
        }
    }

    pub fn root(&self) -> PathBuf {
        self.dir.path().join("Library")
    }

    pub fn options(&self) -> Options {
        self.clock.options(self.cache.path())
    }

    pub fn create(&self) -> Library {
        Library::create(&self.root(), "Test Library", &self.options())
            .unwrap()
            .0
    }

    pub fn open(&self) -> (Library, opal_library::ScanReport) {
        Library::open(&self.root(), &self.options()).unwrap()
    }

    pub fn file(&self, relative: &str) -> PathBuf {
        let mut path = self.root();
        for part in relative.split('/') {
            path.push(part);
        }
        path
    }

    pub fn write(&self, relative: &str, bytes: impl AsRef<[u8]>) {
        let path = self.file(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    pub fn read(&self, relative: &str) -> String {
        std::fs::read_to_string(self.file(relative)).unwrap()
    }

    /// Makes every item file look an hour old and lets the library record
    /// that, so the next open can trust unchanged sizes and times (files
    /// written in the last few seconds are always read again).
    pub fn settle(&self) {
        let old = SystemTime::now() - Duration::from_hours(1);
        for path in self.listing() {
            if path
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("opal"))
            {
                std::fs::File::options()
                    .append(true)
                    .open(self.file(&path))
                    .unwrap()
                    .set_modified(old)
                    .unwrap();
            }
        }
        drop(self.open());
    }

    /// Every file in the library folder, relative, sorted.
    /// Every file in the library but kept versions (`.history/`) and logs.
    pub fn listing(&self) -> Vec<String> {
        let mut found = Vec::new();
        list(&self.root(), &self.root(), &mut found);
        found.sort();
        found
    }
}

fn list(root: &Path, dir: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        // Kept versions are checked by the versions tests.
        if path.is_dir() && (entry.file_name() == ".history" || entry.file_name() == "logs") {
            continue;
        }
        if path.is_dir() {
            list(root, &path, found);
        } else {
            found.push(
                path.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

/// A song with one verse.
pub fn song(title: &str, words: &str) -> Item {
    song_with_id(ItemId::generate(), title, words)
}

pub fn song_with_id(id: ItemId, title: &str, words: &str) -> Item {
    Item::new(
        id,
        title,
        Body::Song {
            core: SongCore::default(),
            content: LyricContent {
                sections: vec![Section {
                    id: "v1".into(),
                    section_type: SectionType::Verse,
                    label: None,
                    slides: vec![vec![Line::Text(words.to_owned())]],
                    extra: opal_model::Extra::default(),
                }],
                ..LyricContent::default()
            },
        },
    )
}

/// The bytes of a canonical song file.
pub fn song_file(id: ItemId, title: &str, words: &str) -> Vec<u8> {
    song_with_id(id, title, words).to_canonical_bytes()
}
