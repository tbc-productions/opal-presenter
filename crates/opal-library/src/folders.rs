//! Folders in the Media and Presentations tabs.
//!
//! A folder is a real folder inside the library's `media/` or
//! `presentations/` folder, so people browsing the library on disk see the
//! same folders as Opal. An item's folder comes from where its file is:
//! `media/Backgrounds/Christmas/snow.opal` is in `Backgrounds/Christmas` of
//! the Media tab. Files anywhere else (`slides/welcome.opal`, or straight
//! in `media/`) are at the top of their tab.
//!
//! Moving an item renames its file, so sync clients see a move rather than
//! a delete and an add, and its id (its identity) stays the same. A move
//! can be undone like any other change. Deleting a folder never deletes
//! items: what was in it moves up into the folder above.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use opal_model::Kind;

use crate::error::LibraryError;
use crate::fsio::{self, absolute, is_hidden};
use crate::library::{
    Change, Edits, FileEdit, Library, Outcome, folder_for, is_item_file, read_optional,
};

/// A tab whose items can be put in folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FolderRoot {
    /// The Media tab: pictures, videos, sounds and live feeds, in `media/`.
    Media,
    /// The Presentations tab: custom slides, countdowns, web pages and
    /// presentation files, in `presentations/`.
    Presentations,
}

impl FolderRoot {
    /// Both, in the order of the tabs.
    pub const ALL: [Self; 2] = [Self::Presentations, Self::Media];

    /// The library folder its folders are in.
    #[must_use]
    pub const fn dir(self) -> &'static str {
        match self {
            Self::Media => "media",
            Self::Presentations => "presentations",
        }
    }

    /// The tab that holds items of `kind`, if it has folders.
    #[must_use]
    pub const fn for_kind(kind: &Kind) -> Option<Self> {
        match kind {
            Kind::Media | Kind::Camera => Some(Self::Media),
            Kind::Presentation | Kind::Slides | Kind::Countdown | Kind::Web => {
                Some(Self::Presentations)
            }
            _ => None,
        }
    }

    /// Whether items of `kind` belong to this tab.
    #[must_use]
    pub fn holds(self, kind: &Kind) -> bool {
        Self::for_kind(kind) == Some(self)
    }
}

/// A folder of a tab, and how many items are in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderInfo {
    /// Its path within the tab, with `/` between folders, such as
    /// `Backgrounds/Christmas`.
    pub path: String,
    /// How many of the tab's items are in it, counting the folders in it.
    pub items: usize,
}

/// The folder an item's file is in, within its tab: empty for the top.
#[must_use]
pub fn folder_of(path: &str, kind: &Kind) -> String {
    let Some(root) = FolderRoot::for_kind(kind) else {
        return String::new();
    };
    path.strip_prefix(root.dir())
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| rest.rsplit_once('/'))
        .map_or_else(String::new, |(folder, _)| folder.to_owned())
}

/// A folder name as it is kept (see [`opal_model::slug::folder_name`]),
/// or why it cannot be one.
pub fn folder_name(name: &str) -> Result<String, LibraryError> {
    opal_model::slug::folder_name(name)
        .ok_or_else(|| LibraryError::InvalidFolderName(name.to_owned()))
}

/// A folder path within a tab as it is kept, each name checked; empty for
/// the top.
pub fn folder_path(path: &str) -> Result<String, LibraryError> {
    opal_model::slug::folder_path(path)
        .ok_or_else(|| LibraryError::InvalidFolderName(path.to_owned()))
}

impl Library {
    /// Every folder of a tab, in order (each before the folders in it).
    #[must_use]
    pub fn folders(&self, root: FolderRoot) -> Vec<FolderInfo> {
        let base = self.root.join(root.dir());
        let mut found = Vec::new();
        list_dirs(&base, "", &mut found);
        found.sort_by_key(|path| natural_key(path));
        let paths: Vec<String> = self
            .entries()
            .into_iter()
            .filter(|entry| root.holds(&entry.summary.kind))
            .map(|entry| entry.path)
            .collect();
        found
            .into_iter()
            .map(|path| {
                let prefix = format!("{}/{path}/", root.dir());
                let items = paths.iter().filter(|p| p.starts_with(&prefix)).count();
                FolderInfo { path, items }
            })
            .collect()
    }

    /// Makes a folder in a tab (and the folders above it, if need be).
    /// Returns its path as kept.
    pub fn create_folder(&mut self, root: FolderRoot, path: &str) -> Result<String, LibraryError> {
        let path = folder_path(path)?;
        if path.is_empty() {
            return Err(LibraryError::InvalidFolderName(String::new()));
        }
        let full = self.root.join(root.dir()).join(&path);
        if exists_ignoring_case(&full) {
            return Err(LibraryError::FolderExists(leaf(&path).to_owned()));
        }
        fs::create_dir_all(&full).map_err(|error| LibraryError::io(&full, error))?;
        Ok(path)
    }

    /// Renames a folder of a tab, keeping everything in it. Returns its new
    /// path within the tab.
    pub fn rename_folder(
        &mut self,
        root: FolderRoot,
        path: &str,
        name: &str,
    ) -> Result<(String, Outcome), LibraryError> {
        let path = self.existing_folder(root, path)?;
        let name = folder_name(name)?;
        let new_path = match path.rsplit_once('/') {
            Some((parent, _)) => format!("{parent}/{name}"),
            None => name.clone(),
        };
        if new_path == path {
            return Ok((path, self.nothing()));
        }
        let from = self.root.join(root.dir()).join(&path);
        let to = self.root.join(root.dir()).join(&new_path);
        // Changing only the case of a name is a rename on every system.
        let case_only = new_path.to_lowercase() == path.to_lowercase();
        if !case_only && exists_ignoring_case(&to) {
            return Err(LibraryError::FolderExists(name));
        }
        let old_prefix = format!("{}/{path}/", root.dir());
        let new_prefix = format!("{}/{new_path}/", root.dir());
        let moves: Vec<(String, String)> = self
            .files
            .keys()
            .filter(|file| file.starts_with(&old_prefix))
            .map(|file| {
                (
                    file.clone(),
                    format!("{new_prefix}{}", &file[old_prefix.len()..]),
                )
            })
            .collect();
        fsio::rename_replacing(&from, &to).map_err(|error| LibraryError::io(&from, error))?;
        let old_dir = format!("{}/{path}", root.dir());
        let new_dir = format!("{}/{new_path}", root.dir());
        self.index.renamed(&old_dir, &new_dir);
        // The other files in it (pictures, videos…) move back on undo too.
        let mut others = Vec::new();
        list_files(&to, &mut others);
        let renames = others
            .iter()
            .filter_map(|file| fsio::relative(&self.root, file))
            .filter(|file| !is_item_file(file))
            .map(|file| (format!("{old_prefix}{}", &file[new_prefix.len()..]), file))
            .collect();
        let mut outcome = self.record_moves(&moves)?;
        outcome.edits.renames = renames;
        Ok((new_path, outcome))
    }

    /// Deletes a folder of a tab. Nothing in it is deleted: its items, its
    /// folders and any other files move up into the folder above. Returns
    /// the item moves, which can be undone.
    pub fn delete_folder(&mut self, root: FolderRoot, path: &str) -> Result<Outcome, LibraryError> {
        let path = self.existing_folder(root, path)?;
        let base = self.root.join(root.dir());
        let folder = base.join(&path);
        let parent = folder.parent().unwrap_or(&base).to_owned();
        let mut files = Vec::new();
        list_files(&folder, &mut files);
        let mut planned: BTreeSet<PathBuf> = BTreeSet::new();
        let mut moves = Vec::new();
        let mut renames = Vec::new();
        for from in files {
            let Ok(inside) = from.strip_prefix(&folder) else {
                continue;
            };
            let to = free_path(&parent.join(inside), &planned);
            planned.insert(to.clone());
            if let Some(dir) = to.parent() {
                fs::create_dir_all(dir).map_err(|error| LibraryError::io(dir, error))?;
            }
            fsio::rename_replacing(&from, &to).map_err(|error| LibraryError::io(&from, error))?;
            if let (Some(old), Some(new)) = (
                fsio::relative(&self.root, &from),
                fsio::relative(&self.root, &to),
            ) {
                if is_item_file(&old) {
                    moves.push((old, new));
                } else {
                    self.index.renamed(&old, &new);
                    renames.push((old, new));
                }
            }
        }
        // Only hidden files (a file manager's own) are left.
        fs::remove_dir_all(&folder).map_err(|error| LibraryError::io(&folder, error))?;
        let mut outcome = self.record_moves(&moves)?;
        outcome.edits.renames = renames;
        Ok(outcome)
    }

    /// Moves items into a folder of their tab (`""` for the top, which is
    /// the usual folder for their kind). Their ids stay the same; only
    /// their files move. Items already there, and items of other tabs, are
    /// left where they are.
    pub fn move_to_folder(
        &mut self,
        ids: &[opal_model::ItemId],
        folder: &str,
    ) -> Result<Outcome, LibraryError> {
        let folder = folder_path(folder)?;
        let mut moves = Vec::new();
        let mut renames = Vec::new();
        let mut rewrites = Vec::new();
        let mut planned: BTreeSet<PathBuf> = BTreeSet::new();
        for id in ids {
            let entry = self.entry(id).ok_or(LibraryError::ItemNotFound(*id))?;
            let kind = entry.summary.kind.clone();
            let Some(root) = FolderRoot::for_kind(&kind) else {
                return Err(LibraryError::BadRequest(format!(
                    "{id} is not in the Media or Presentations tab, so it can't go in a folder"
                )));
            };
            let dir = if folder.is_empty() {
                // Back at the top: the usual folder for its kind.
                if folder_of(&entry.path, &kind).is_empty() {
                    continue;
                }
                folder_for(&kind).to_owned()
            } else {
                let dir = format!("{}/{folder}", root.dir());
                if !absolute(&self.root, &dir).is_dir() {
                    return Err(LibraryError::FolderNotFound(folder.clone()));
                }
                dir
            };
            let name = entry.path.rsplit('/').next().unwrap_or(&entry.path);
            let current = entry.path.rsplit_once('/').map_or("", |(dir, _)| dir);
            if current == dir {
                continue;
            }
            let to = free_path(&absolute(&self.root, &format!("{dir}/{name}")), &planned);
            planned.insert(to.clone());
            let from = absolute(&self.root, &entry.path);
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|error| LibraryError::io(parent, error))?;
            }
            fsio::rename_replacing(&from, &to).map_err(|error| LibraryError::io(&from, error))?;
            if let Some(new) = fsio::relative(&self.root, &to) {
                if let Some(rewritten) = self.move_files_with(&entry.path, &new, &mut renames)? {
                    rewrites.push((new.clone(), rewritten));
                }
                moves.push((entry.path.clone(), new));
            }
        }
        let mut outcome = self.record_moves(&moves)?;
        // The items whose files moved name them where they are now.
        let rewritten = self.write_and_trash(rewrites, &[])?;
        // One change per item: the last says where it is and what it holds.
        for change in rewritten.changes {
            if let Change::Changed { entry, .. } = &change {
                let id = entry.summary.id;
                outcome.changes.retain(
                    |earlier| !matches!(earlier, Change::Changed { entry, .. } if entry.summary.id == id),
                );
            }
            outcome.changes.push(change);
        }
        outcome.edits.files.extend(rewritten.edits.files);
        outcome.edits.renames = renames;
        Ok(outcome)
    }

    /// Moves a media or presentation item's own file (when it is beside
    /// the item) and its `.files` folder along with the item, which moved
    /// from `old` to `new`, adding the moves to `renames`. Returns the
    /// item's bytes naming its files where they are now, if any moved.
    fn move_files_with(
        &mut self,
        old: &str,
        new: &str,
        renames: &mut Vec<(String, String)>,
    ) -> Result<Option<Vec<u8>>, LibraryError> {
        use crate::assets::{files_dir, free_name, join, move_file, own_file, parent};
        let full = absolute(&self.root, new);
        let Some(bytes) = read_optional(&full)? else {
            return Ok(None);
        };
        let Ok(loaded) = opal_model::Item::from_slice(&bytes) else {
            return Ok(None);
        };
        let mut item = loaded.item;
        let mut changed = false;
        let (old_dir, new_dir) = (parent(old), parent(new));
        if let Some(own) = own_file(&item).cloned()
            && let Some(at) = item
                .assets
                .iter()
                .position(|entry| Some(entry.blake3.as_str()) == own.hash())
        {
            let path = item.assets[at].path.clone();
            if !path.is_empty() && parent(&path) == old_dir && absolute(&self.root, &path).is_file()
            {
                let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
                let to = join(
                    new_dir,
                    &free_name(&self.root, new_dir, &name, &BTreeSet::new()),
                );
                move_file(&self.root, &path, &to)
                    .map_err(|error| LibraryError::io(absolute(&self.root, &path), error))?;
                self.index.renamed(&path, &to);
                if let Some(hash) = own.hash() {
                    opal_model::asset::locations::record(&self.root, hash, &to);
                }
                renames.push((path, to.clone()));
                item.assets[at].path = to;
                changed = true;
            }
        }
        let (old_files, new_files) = (files_dir(old), files_dir(new));
        if absolute(&self.root, &old_files).is_dir() && !absolute(&self.root, &new_files).exists() {
            move_file(&self.root, &old_files, &new_files)
                .map_err(|error| LibraryError::io(absolute(&self.root, &old_files), error))?;
            self.index.renamed(&old_files, &new_files);
            let prefix = format!("{old_files}/");
            for entry in &mut item.assets {
                if let Some(rest) = entry.path.strip_prefix(&prefix) {
                    entry.path = format!("{new_files}/{rest}");
                    if let Some(hash) = entry.hash() {
                        opal_model::asset::locations::record(&self.root, hash, &entry.path);
                    }
                    changed = true;
                }
            }
            renames.push((old_files, new_files));
        }
        Ok(changed.then(|| item.to_canonical_bytes()))
    }

    /// The folder `path` of a tab as kept, if it is there.
    fn existing_folder(&self, root: FolderRoot, path: &str) -> Result<String, LibraryError> {
        let path = folder_path(path)?;
        if path.is_empty() || !self.root.join(root.dir()).join(&path).is_dir() {
            return Err(LibraryError::FolderNotFound(path));
        }
        Ok(path)
    }

    /// Takes in files already renamed (old and new library-relative
    /// paths) as moves: the same items at new paths, which can be undone.
    fn record_moves(&mut self, moves: &[(String, String)]) -> Result<Outcome, LibraryError> {
        let mut edits = Vec::new();
        let mut updates = Vec::new();
        for (old, new) in moves {
            let full = absolute(&self.root, new);
            let Some(bytes) = read_optional(&full)? else {
                continue;
            };
            let previous = self.files.get(old).cloned();
            let metadata = fs::metadata(&full).map_err(|error| LibraryError::io(&full, error))?;
            let record = self.read_record(&full, &metadata, previous.as_ref());
            updates.push((old.clone(), None));
            updates.push((new.clone(), Some(record)));
            let bytes: std::sync::Arc<[u8]> = bytes.into();
            edits.push(FileEdit {
                path: new.clone(),
                before: None,
                after: Some(bytes.clone()),
            });
            edits.push(FileEdit {
                path: old.clone(),
                before: Some(bytes),
                after: None,
            });
        }
        let changes = self.update(updates, false);
        Ok(Outcome {
            changes,
            edits: Edits {
                library: self.id(),
                files: edits,
                renames: Vec::new(),
            },
        })
    }
}

/// The last name of a folder path.
fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether `path` exists, or a folder beside it has the same name in
/// another case (on a case-sensitive system the two would be confused).
fn exists_ignoring_case(path: &Path) -> bool {
    if path.exists() {
        return true;
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str()))
    else {
        return false;
    };
    let lower = name.to_lowercase();
    fs::read_dir(parent).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.to_lowercase() == lower)
        })
    })
}

/// `path`, or `name-2`, `name-3`… beside it, whichever is free (on disk and
/// among `planned`).
fn free_path(path: &Path, planned: &BTreeSet<PathBuf>) -> PathBuf {
    let taken = |candidate: &Path| candidate.exists() || planned.contains(candidate);
    if !taken(path) {
        return path.to_owned();
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("item");
    let extension = path.extension().and_then(|e| e.to_str());
    (2..u32::MAX)
        .map(|n| {
            let name = match extension {
                Some(extension) => format!("{stem}-{n}.{extension}"),
                None => format!("{stem}-{n}"),
            };
            path.with_file_name(name)
        })
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| path.to_owned())
}

/// The folders under `dir` (not hidden), as paths from where the walk
/// started.
fn list_dirs(dir: &Path, prefix: &str, found: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        // An item's `.files` folder belongs to the item, not the tab.
        if is_hidden(&name)
            || name.ends_with(crate::assets::FILES_SUFFIX)
            || !entry.file_type().is_ok_and(|t| t.is_dir())
        {
            continue;
        }
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        list_dirs(&entry.path(), &path, found);
        found.push(path);
    }
}

/// Every file under `dir` that is not hidden.
fn list_files(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let hidden = entry.file_name().to_str().is_none_or(is_hidden);
        if hidden {
            continue;
        }
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => list_files(&entry.path(), found),
            Ok(kind) if kind.is_file() => found.push(entry.path()),
            _ => {}
        }
    }
}

/// A key that sorts folder paths, or names, as people expect: folder by
/// folder, ignoring case and accents, with numbers by value (`Week 2`
/// before `Week 10`).
#[must_use]
pub fn natural_key(path: &str) -> Vec<Vec<(String, u64)>> {
    path.split('/')
        .map(|name| {
            let folded = crate::search::fold(name);
            let mut parts = Vec::new();
            let mut text = String::new();
            let mut digits = String::new();
            for c in folded.chars() {
                if c.is_ascii_digit() {
                    digits.push(c);
                } else {
                    if !digits.is_empty() {
                        parts.push((
                            std::mem::take(&mut text),
                            digits.parse().unwrap_or(u64::MAX),
                        ));
                        digits.clear();
                    }
                    text.push(c);
                }
            }
            parts.push((text, digits.parse().unwrap_or(0)));
            parts
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_come_from_paths() {
        assert_eq!(
            folder_of("media/Backgrounds/Christmas/snow.opal", &Kind::Media),
            "Backgrounds/Christmas"
        );
        assert_eq!(folder_of("media/snow.opal", &Kind::Media), "");
        assert_eq!(folder_of("cameras/stage.opal", &Kind::Camera), "");
        assert_eq!(
            folder_of("presentations/Sermons/week-1.opal", &Kind::Slides),
            "Sermons"
        );
        assert_eq!(folder_of("media/Backgrounds/x.opal", &Kind::Slides), "");
        assert_eq!(folder_of("songs/a/b.opal", &Kind::Song), "");
    }

    #[test]
    fn folders_sort_naturally() {
        let mut paths = vec!["Week 10", "week 2", "Ángel", "Week 2/b", "B"];
        paths.sort_by_key(|path| natural_key(path));
        assert_eq!(paths, ["Ángel", "B", "week 2", "Week 2/b", "Week 10"]);
    }
}
