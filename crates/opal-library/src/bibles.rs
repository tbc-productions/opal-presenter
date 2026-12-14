//! Bibles in a library: `.opal-bible` files in its `bibles/` folder.
//!
//! A Bible is named by its file's name without the extension (`web` for
//! `bibles/web.opal-bible`). They are not items: they are large, read far
//! more than written, and are not searched with the library's items.

use std::path::{Path, PathBuf};

use opal_bible::{Bible, BibleInfo};

use crate::error::LibraryError;
use crate::library::Library;

/// The folder Bibles are kept in.
pub const BIBLES_DIR: &str = "bibles";
/// A Bible file's extension.
pub const BIBLE_EXTENSION: &str = "opal-bible";

/// A Bible the library has.
#[derive(Debug, Clone, PartialEq)]
pub struct BibleEntry {
    /// Its id: the file's name without the extension.
    pub id: String,
    /// Its details.
    pub info: BibleInfo,
    /// How many books it has.
    pub books: usize,
}

impl Library {
    pub(crate) fn bible_path(&self, id: &str) -> Option<PathBuf> {
        let safe = !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        safe.then(|| {
            self.root
                .join(BIBLES_DIR)
                .join(format!("{id}.{BIBLE_EXTENSION}"))
        })
    }

    /// The library's Bibles, by name. Files that can't be read are left
    /// out.
    #[must_use]
    pub fn bibles(&self) -> Vec<BibleEntry> {
        let Ok(dir) = std::fs::read_dir(self.root.join(BIBLES_DIR)) else {
            return Vec::new();
        };
        let mut bibles: Vec<BibleEntry> = dir
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                let id = path
                    .extension()
                    .filter(|e| e.eq_ignore_ascii_case(BIBLE_EXTENSION))
                    .and(path.file_stem())?
                    .to_str()?
                    .to_owned();
                let file = std::fs::File::open(&path).ok()?;
                let (info, books) = Bible::read_summary(std::io::BufReader::new(file)).ok()?;
                Some(BibleEntry { id, info, books })
            })
            .collect();
        bibles.sort_by_key(|bible| bible.info.name.to_lowercase());
        bibles
    }

    /// When the Bible `id`'s file last changed, if the library has it.
    #[must_use]
    pub fn bible_modified(&self, id: &str) -> Option<std::time::SystemTime> {
        let path = self.bible_path(id)?;
        std::fs::metadata(path).and_then(|m| m.modified()).ok()
    }

    /// Reads the Bible `id`.
    ///
    /// # Errors
    ///
    /// When the library has no such Bible, or it can't be read.
    pub fn read_bible(&self, id: &str) -> Result<Bible, LibraryError> {
        let missing = || LibraryError::BadRequest(format!("the library has no Bible `{id}`"));
        let path = self.bible_path(id).ok_or_else(missing)?;
        let file = std::fs::File::open(&path).map_err(|_| missing())?;
        Bible::read(std::io::BufReader::new(file))
            .map_err(|error| LibraryError::BadRequest(format!("{}: {error}", path.display())))
    }

    /// Changes the details of the Bible `id` with `change`, keeping its
    /// books and any fields Opal doesn't know. Returns its details now.
    ///
    /// # Errors
    ///
    /// When the library has no such Bible, or it can't be read or saved.
    pub fn set_bible_details(
        &self,
        id: &str,
        change: impl FnOnce(&mut BibleInfo),
    ) -> Result<BibleInfo, LibraryError> {
        let mut bible = self.read_bible(id)?;
        change(&mut bible.info);
        let mut bytes = std::io::Cursor::new(Vec::new());
        bible
            .write(&mut bytes)
            .map_err(|error| LibraryError::BadRequest(error.to_string()))?;
        let path = self
            .bible_path(id)
            .ok_or_else(|| LibraryError::BadRequest(format!("the library has no Bible `{id}`")))?;
        crate::fsio::write_atomic(&path, bytes.get_ref())
            .map_err(|error| LibraryError::io(Path::new(&path), error))?;
        Ok(bible.info)
    }

    /// Removes the Bible `id`, moving its file to the library's trash, where
    /// it is kept 30 days.
    ///
    /// # Errors
    ///
    /// When the library has no such Bible, or its file can't be moved.
    pub fn remove_bible(&self, id: &str) -> Result<(), LibraryError> {
        let missing = || LibraryError::BadRequest(format!("the library has no Bible `{id}`"));
        let path = self.bible_path(id).ok_or_else(missing)?;
        if !path.is_file() {
            return Err(missing());
        }
        let relative = format!("{BIBLES_DIR}/{id}.{BIBLE_EXTENSION}");
        crate::trash::move_to_trash(&self.root, &relative, self.now())
            .map_err(|error| LibraryError::io(&path, error))?;
        Ok(())
    }

    /// Imports a Bible from OSIS, Zefania or OpenSong `texts`, CSV, or USX files (one book
    /// each), saving it as `bibles/<abbreviation>.opal-bible`. Returns it.
    ///
    /// # Errors
    ///
    /// When the files are not a Bible, or it can't be saved.
    pub fn import_bible(&self, texts: &[&str]) -> Result<BibleEntry, LibraryError> {
        let bible = opal_bible::import::import(texts)
            .map_err(|error| LibraryError::BadRequest(error.to_string()))?;
        self.add_bible(bible)
    }

    /// Adds the Bibles that ship with Opal ([`opal_bible::bundled`]), or
    /// only the one whose file name is `only` (`bsb`, `kjv` or `web`),
    /// skipping any the library already has by name. Returns those added.
    ///
    /// # Errors
    ///
    /// When `only` names none of them, or one can't be saved.
    pub fn add_bundled_bibles(&self, only: Option<&str>) -> Result<Vec<BibleEntry>, LibraryError> {
        if let Some(only) = only
            && !opal_bible::bundled::BUNDLED
                .iter()
                .any(|(file, _)| *file == only)
        {
            return Err(LibraryError::BadRequest(format!(
                "Opal has no bundled Bible called {only:?}; use bsb, kjv or web."
            )));
        }
        let have: Vec<String> = self.bibles().into_iter().map(|b| b.info.name).collect();
        let mut added = Vec::new();
        for (file, bytes) in opal_bible::bundled::BUNDLED {
            if only.is_some_and(|only| only != file) {
                continue;
            }
            let bible = opal_bible::Bible::read(std::io::Cursor::new(bytes))
                .map_err(|error| LibraryError::BadRequest(error.to_string()))?;
            if have.contains(&bible.info.name) {
                continue;
            }
            added.push(self.add_bible(bible)?);
        }
        Ok(added)
    }

    /// Saves `bible` as `bibles/<abbreviation>.opal-bible` (a number added
    /// when that is taken). Returns it.
    ///
    /// # Errors
    ///
    /// When it can't be saved.
    pub fn add_bible(&self, bible: opal_bible::Bible) -> Result<BibleEntry, LibraryError> {
        let base = opal_model::slug::slug(if bible.info.abbreviation.is_empty() {
            &bible.info.name
        } else {
            &bible.info.abbreviation
        });
        let base = if base.is_empty() {
            "bible".to_owned()
        } else {
            base
        };
        let dir = self.root.join(BIBLES_DIR);
        let id = (1..10_000)
            .map(|n| {
                if n == 1 {
                    base.clone()
                } else {
                    format!("{base}-{n}")
                }
            })
            .find(|id| !dir.join(format!("{id}.{BIBLE_EXTENSION}")).exists())
            .unwrap_or(base);
        let mut bytes = std::io::Cursor::new(Vec::new());
        bible
            .write(&mut bytes)
            .map_err(|error| LibraryError::BadRequest(error.to_string()))?;
        let path: PathBuf = dir.join(format!("{id}.{BIBLE_EXTENSION}"));
        crate::fsio::write_atomic(&path, bytes.get_ref())
            .map_err(|error| LibraryError::io(Path::new(&path), error))?;
        Ok(BibleEntry {
            id,
            books: bible.books.len(),
            info: bible.info,
        })
    }
}
