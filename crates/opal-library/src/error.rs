//! Why a library operation failed.

use std::io;
use std::path::PathBuf;

use opal_model::{Issue, ItemId, LoadError};
use serde::{Deserialize, Serialize};

/// A problem reading one file, with a Fluent message for the interface
/// (`i18n/en-AU/library.ftl`) and English for logs and assistants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileProblem {
    /// The Fluent message, such as `library-load-not-json`.
    pub fluent_id: String,
    /// Its variables.
    pub args: Vec<(String, String)>,
    /// The problem in English.
    pub message: String,
}

impl FileProblem {
    /// The Fluent message for a file the system could not read
    /// (`i18n/en-AU/storage.ftl`), with its variable `problem`.
    pub const IO: &'static str = "storage-file-io";

    pub(crate) fn load(error: &LoadError) -> Self {
        Self {
            fluent_id: error.fluent_id().to_owned(),
            args: error
                .fluent_args()
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
            message: error.to_string(),
        }
    }

    pub(crate) fn io(error: &io::Error) -> Self {
        Self {
            fluent_id: Self::IO.to_owned(),
            args: vec![("problem".to_owned(), error.to_string())],
            message: format!("the file could not be read: {error}"),
        }
    }
}

/// Why a library operation failed.
#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    /// The folder has no `library.opal-library`.
    #[error("{} is not an Opal library (it has no library.opal-library file)", path.display())]
    NotALibrary {
        /// The folder.
        path: PathBuf,
    },
    /// Creating a library where there already is one.
    #[error("{} is already an Opal library", path.display())]
    AlreadyALibrary {
        /// The folder.
        path: PathBuf,
    },
    /// The manifest could not be read.
    #[error("the library's manifest could not be read: {error}")]
    Manifest {
        /// Why.
        error: LoadError,
    },
    /// Reading or writing a file failed.
    #[error("{}: {source}", path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// What the system said.
        source: io::Error,
    },
    /// No item has this id.
    #[error("there is no item {0} in this library")]
    ItemNotFound(ItemId),
    /// The item was made by a newer version of Opal.
    #[error("item {0} was made by a newer version of Opal, so this version cannot change it")]
    ReadOnly(ItemId),
    /// The item breaks rules of the format, so it is not written.
    #[error("the item has {} error(s), for example {}", issues.len(), issues.first().map_or_else(String::new, ToString::to_string))]
    Invalid {
        /// Every error (warnings are not listed).
        issues: Vec<Issue>,
    },
    /// The item's file cannot be read.
    #[error("{path} could not be read: {}", problem.message)]
    Unreadable {
        /// The library-relative path.
        path: String,
        /// Why.
        problem: FileProblem,
    },
    /// Undo or redo found a file changed since Opal wrote it, so it left
    /// everything as it was.
    #[error("{path} has been changed outside Opal since, so it was left as it is")]
    ChangedOutside {
        /// The library-relative path.
        path: String,
    },
    /// Undo or redo of a change made in a different library.
    #[error("that change was made in another library")]
    OtherLibrary,
    /// A pack cannot be read or imported.
    #[error("{0}")]
    Pack(crate::pack::PackError),
    /// A folder with this name is already there.
    #[error("there is already a folder called {0} there")]
    FolderExists(String),
    /// There is no such folder.
    #[error("there is no folder {0}")]
    FolderNotFound(String),
    /// A folder cannot have this name.
    #[error("{0:?} cannot be a folder name")]
    InvalidFolderName(String),
    /// Something the request named is not valid, such as a file that is
    /// not part of the conflict.
    #[error("{0}")]
    BadRequest(String),
}

impl LibraryError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
