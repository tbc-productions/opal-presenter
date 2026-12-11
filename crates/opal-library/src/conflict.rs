//! Several files with one item id: sync conflicts and copies, and resolving
//! them.
//!
//! A sync client that cannot merge two edits keeps both as two files
//! (`name (Tyler's conflicted copy 2026-11-29).opal`), and a person who
//! copies a file to start a new song from it copies its id too. Either way
//! the library ends up with two files claiming one item. Opal keeps showing
//! one of them (the [primary](Library::entry)) and lists the group as a
//! [`Conflict`] with everything an interface needs to show the files side by
//! side, plus a suggested [`Resolution`].

use std::fs;
use std::time::SystemTime;

use opal_model::validate::validate_item_in;
use opal_model::{Issue, Item, ItemId};

use crate::error::{FileProblem, LibraryError};
use crate::fsio::{absolute, rfc3339_utc};
use crate::library::{Library, Outcome};
use crate::merge::{MergeError, add_as_variation};
use crate::naming::{CopyName, classify};

/// How the files came to share an id, judging by their names and contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConflictKind {
    /// A sync client kept both sides of a conflict.
    SyncConflict,
    /// Someone copied the file, probably to make a new item from it: the
    /// copy has a file manager's copy name or a different title.
    Copy,
    /// Two files with one id and nothing else to go on (for example the
    /// same file in two folders).
    DuplicateId,
}

/// One of the files in a conflict.
#[derive(Debug, Clone, PartialEq)]
pub struct ConflictFile {
    /// The file, relative to the library folder.
    pub path: String,
    /// Whether this is the file Opal shows for the item meanwhile.
    pub primary: bool,
    /// What its name says about where it came from.
    pub name: Option<CopyName>,
    /// Its size in bytes.
    pub size: u64,
    /// When the file was last written.
    pub file_modified: Option<SystemTime>,
    /// Whether its bytes are the same as the primary file's.
    pub identical: bool,
    /// The item in it, if it can be read.
    pub item: Option<Item>,
    /// Whether it was made by a newer version of Opal.
    pub read_only: bool,
    /// Why it cannot be read, if it cannot.
    pub problem: Option<FileProblem>,
}

/// A way to resolve a conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// Keep this file; move the others to the trash.
    KeepOne {
        /// The file to keep.
        keep: String,
    },
    /// Make this file a separate item, with a new id.
    KeepSeparate {
        /// The file that gets a new id.
        file: String,
    },
    /// Add the song or slides in `from` to the one in `into` as a new
    /// variation, then move `from` to the trash.
    AddAsVariation {
        /// The file whose arrangement becomes the variation.
        from: String,
        /// The file that gains it.
        into: String,
        /// The variation's name. Defaults to `from`'s title.
        name: Option<String>,
    },
}

/// Several files with one item id.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    /// The id they share.
    pub id: ItemId,
    /// How they probably came about.
    pub kind: ConflictKind,
    /// The files, the primary first.
    pub files: Vec<ConflictFile>,
    /// What Opal suggests doing.
    pub suggested: Resolution,
}

impl Library {
    /// Every conflict, reading each file involved.
    #[must_use]
    pub fn conflicts(&self) -> Vec<Conflict> {
        self.conflicted_ids()
            .iter()
            .filter_map(|id| self.conflict(id))
            .collect()
    }

    /// The conflict over this id, if more than one file has it.
    #[must_use]
    pub fn conflict(&self, id: &ItemId) -> Option<Conflict> {
        let primary = self.primary(id)?.to_owned();
        let records = self.files_of(id);
        if records.len() < 2 {
            return None;
        }
        let primary_hash = records
            .iter()
            .find(|(path, _)| *path == primary)
            .map(|(_, record)| record.hash.clone());
        let mut files: Vec<ConflictFile> = records
            .iter()
            .map(|(path, record)| {
                let full = absolute(&self.root, path);
                let metadata = fs::metadata(&full).ok();
                let (item, read_only, problem) = match self.read_file(path) {
                    Ok(read) => (Some(read.item), read.read_only, None),
                    Err(LibraryError::Unreadable { problem, .. }) => (None, false, Some(problem)),
                    Err(LibraryError::Io { source, .. }) => {
                        (None, false, Some(FileProblem::io(&source)))
                    }
                    Err(_) => (None, false, record.problem.clone()),
                };
                ConflictFile {
                    primary: *path == primary,
                    name: classify(path),
                    size: metadata
                        .as_ref()
                        .map_or(record.stamp.size, fs::Metadata::len),
                    file_modified: metadata.and_then(|m| m.modified().ok()),
                    identical: Some(&record.hash) == primary_hash.as_ref(),
                    path: (*path).to_owned(),
                    item,
                    read_only,
                    problem,
                }
            })
            .collect();
        files.sort_by(|a, b| b.primary.cmp(&a.primary).then_with(|| a.path.cmp(&b.path)));
        let (kind, suggested) = classify_group(&files);
        Some(Conflict {
            id: *id,
            kind,
            files,
            suggested,
        })
    }

    /// Resolves a conflict. Every file named must be one of the conflict's.
    pub fn resolve_conflict(
        &mut self,
        id: &ItemId,
        resolution: &Resolution,
    ) -> Result<Outcome, LibraryError> {
        let paths: Vec<String> = self
            .files_of(id)
            .iter()
            .map(|(path, _)| (*path).to_owned())
            .collect();
        if paths.len() < 2 {
            return Err(LibraryError::BadRequest(format!(
                "item {id} is not in conflict; only one file has its id"
            )));
        }
        let member = |path: &str| {
            if paths.iter().any(|p| p == path) {
                Ok(())
            } else {
                Err(LibraryError::BadRequest(format!(
                    "{path} is not one of the files with id {id} ({})",
                    paths.join(", ")
                )))
            }
        };
        match resolution {
            Resolution::KeepOne { keep } => {
                member(keep)?;
                let others: Vec<String> = paths.iter().filter(|p| *p != keep).cloned().collect();
                self.write_and_trash(Vec::new(), &others)
            }
            Resolution::KeepSeparate { file } => {
                member(file)?;
                let read = self.read_writable(file)?;
                let mut item = read;
                item.id = ItemId::generate();
                item.modified = Some(rfc3339_utc(self.now()).into());
                self.write_and_trash(vec![(file.clone(), item.to_canonical_bytes())], &[])
            }
            Resolution::AddAsVariation { from, into, name } => {
                member(from)?;
                member(into)?;
                if from == into {
                    return Err(LibraryError::BadRequest(
                        "a file cannot be added as a variation of itself".into(),
                    ));
                }
                let theirs = self.read_file(from)?.item;
                let mut ours = self.read_writable(into)?;
                let name = name.clone().unwrap_or_else(|| theirs.title.clone());
                add_as_variation(&mut ours, &theirs, &name).map_err(|MergeError::NotLyrics| {
                    LibraryError::BadRequest(
                        "only songs and slides can be added as a variation of each other".into(),
                    )
                })?;
                let errors: Vec<Issue> = validate_item_in(&ours, self.manifest())
                    .into_iter()
                    .filter(Issue::is_error)
                    .collect();
                if !errors.is_empty() {
                    return Err(LibraryError::Invalid { issues: errors });
                }
                ours.modified = Some(rfc3339_utc(self.now()).into());
                self.write_and_trash(
                    vec![(into.clone(), ours.to_canonical_bytes())],
                    std::slice::from_ref(from),
                )
            }
        }
    }

    fn read_writable(&self, path: &str) -> Result<Item, LibraryError> {
        let read = self.read_file(path)?;
        if read.read_only {
            return Err(LibraryError::ReadOnly(read.item.id));
        }
        Ok(read.item)
    }
}

/// Works out how a group of same-id files came about, and what to suggest.
fn classify_group(files: &[ConflictFile]) -> (ConflictKind, Resolution) {
    let primary = files.iter().find(|f| f.primary).unwrap_or(&files[0]);
    let others: Vec<&ConflictFile> = files.iter().filter(|f| !f.primary).collect();
    let keep_primary = Resolution::KeepOne {
        keep: primary.path.clone(),
    };
    if files
        .iter()
        .any(|f| matches!(f.name, Some(CopyName::SyncConflict(_))))
    {
        return (ConflictKind::SyncConflict, keep_primary);
    }
    let title = |f: &ConflictFile| f.item.as_ref().map(|item| item.title.clone());
    let copy = others
        .iter()
        .find(|f| f.name == Some(CopyName::Copy))
        .or_else(|| others.iter().find(|f| title(f) != title(primary)));
    if let Some(copy) = copy {
        return (
            ConflictKind::Copy,
            Resolution::KeepSeparate {
                file: copy.path.clone(),
            },
        );
    }
    if others.iter().all(|f| f.identical) {
        (ConflictKind::DuplicateId, keep_primary)
    } else {
        (
            ConflictKind::DuplicateId,
            Resolution::KeepSeparate {
                file: others[0].path.clone(),
            },
        )
    }
}
