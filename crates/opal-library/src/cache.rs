//! The library's cache in the app's cache folder: what start-up found in
//! each file, so unchanged files are not read again.
//!
//! The cache lives in `<cache folder>/<library id>/library.sqlite`, never
//! in the library folder (SQLite files in synced folders get corrupted). It
//! can be deleted at any time; Opal rebuilds it from the files. A damaged
//! cache, one from another version of this code, or one made for a library
//! folder somewhere else (a copied library keeps its id) is started again.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, params};

use crate::library::FileRecord;

/// The cache's layout. Changing the tables (or what a summary holds) means
/// changing this, which makes existing caches start again.
const SCHEMA: i32 = 7;

/// The cache file's name inside a library's cache folder.
pub const CACHE_FILE: &str = "library.sqlite";

pub(crate) struct Cache {
    pub(crate) conn: Connection,
    path: Option<PathBuf>,
}

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cache")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Cache {
    /// Whether the cache is kept in a file (not only in memory).
    pub(crate) const fn is_on_disk(&self) -> bool {
        self.path.is_some()
    }

    /// Opens (or makes) the cache in `dir` for the library at `root`. Never
    /// fails: if the cache cannot be used, an empty one in memory is used
    /// instead, and start-up reads every file.
    pub fn open(dir: &Path, root: &Path) -> Self {
        let path = dir.join(CACHE_FILE);
        let opened = fs::create_dir_all(dir)
            .ok()
            .and_then(|()| Self::open_file(&path, root).ok())
            .or_else(|| {
                // Damaged: start again.
                let _ = fs::remove_file(&path);
                Self::open_file(&path, root).ok()
            });
        opened.unwrap_or_else(|| {
            let conn = Connection::open_in_memory().expect("SQLite can always open in memory");
            let cache = Self { conn, path: None };
            cache.create_tables(root).expect("tables in memory");
            cache
        })
    }

    fn open_file(path: &Path, root: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let cache = Self {
            conn,
            path: Some(path.to_owned()),
        };
        let version: i32 = cache
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version != 0 && version != SCHEMA {
            // Another layout: start again with a fresh file.
            return Err(rusqlite::Error::InvalidQuery);
        }
        cache.create_tables(root)?;
        let stored: Option<String> = cache
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'root'", [], |row| {
                row.get(0)
            })
            .optional()?;
        let here = root.to_string_lossy().into_owned();
        if stored.as_deref() != Some(here.as_str()) {
            cache.clear()?;
            cache.conn.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('root', ?1)",
                params![here],
            )?;
        }
        Ok(cache)
    }

    fn create_tables(&self, root: &Path) -> rusqlite::Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS files (path TEXT PRIMARY KEY, record TEXT NOT NULL);",
        )?;
        self.conn.execute_batch(crate::search::TABLES)?;
        self.conn.pragma_update(None, "user_version", SCHEMA)?;
        if self.path.is_none() {
            self.conn.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('root', ?1)",
                params![root.to_string_lossy()],
            )?;
        }
        Ok(())
    }

    /// Forgets every file, and empties the search index.
    pub fn clear(&self) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM files", [])?;
        crate::search::clear(&self.conn)
    }

    /// What the cache remembers about each file.
    pub fn files(&self) -> HashMap<String, FileRecord> {
        let mut found = HashMap::new();
        let Ok(mut statement) = self.conn.prepare("SELECT path, record FROM files") else {
            return found;
        };
        let Ok(rows) = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        }) else {
            return found;
        };
        for (path, record) in rows.flatten() {
            if let Ok(record) = serde_json::from_str(&record) {
                found.insert(path, record);
            }
        }
        found
    }

    /// Remembers a file. Failures are ignored: the cache only saves time.
    pub fn put(&self, path: &str, record: &FileRecord) {
        if let Ok(json) = serde_json::to_string(record) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO files (path, record) VALUES (?1, ?2)",
                params![path, json],
            );
        }
    }

    /// Forgets a file.
    pub fn remove(&self, path: &str) {
        let _ = self
            .conn
            .execute("DELETE FROM files WHERE path = ?1", params![path]);
    }

    /// Runs `body` in one transaction, which makes many writes fast.
    pub fn batch<T>(&self, body: impl FnOnce() -> T) -> T {
        let began = self.conn.execute_batch("BEGIN").is_ok();
        let result = body();
        if began {
            let _ = self.conn.execute_batch("COMMIT");
        }
        result
    }
}
