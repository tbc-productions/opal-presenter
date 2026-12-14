//! How many items a library folder holds and how much room it takes,
//! read without opening the library (`library.stats`).

use std::fs;
use std::io;
use std::path::Path;

use crate::error::LibraryError;
use crate::library::walk;

/// What a library folder holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FolderStats {
    /// Its item files, found the way the library finds them when it opens:
    /// `*.opal` anywhere, but not in hidden folders (the trash, versions)
    /// or an old `services` folder. A file in sync conflict counts once
    /// for each copy.
    pub items: usize,
    /// The bytes in every file in the folder: items, their files, kept
    /// versions, the trash and Bibles. Symbolic links aren't followed.
    pub bytes: u64,
}

/// Counts the items in the library folder `root` and adds up its size,
/// without opening it. Fails when the folder isn't there or can't be read.
pub fn folder_stats(root: &Path) -> Result<FolderStats, LibraryError> {
    let metadata = fs::metadata(root).map_err(|error| LibraryError::io(root, error))?;
    if !metadata.is_dir() {
        return Err(LibraryError::io(
            root,
            io::Error::new(io::ErrorKind::NotADirectory, "it isn't a folder"),
        ));
    }
    let bytes = size(root).map_err(|error| LibraryError::io(root, error))?;
    let mut found = Vec::new();
    walk(root, root, &mut found, &mut 0, false);
    Ok(FolderStats {
        items: found.len(),
        bytes,
    })
}

/// The bytes in every file under `folder`, not following symbolic links.
/// Only `folder` itself must be readable; a folder inside it that can't be
/// read counts as empty.
fn size(folder: &Path) -> io::Result<u64> {
    let mut total = 0;
    for entry in fs::read_dir(folder)?.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            total += size(&entry.path()).unwrap_or(0);
        } else if kind.is_file() {
            total += entry.metadata().map_or(0, |m| m.len());
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, bytes: usize) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![b'x'; bytes]).unwrap();
    }

    #[test]
    fn counts_items_and_adds_up_every_file() {
        let root = std::env::temp_dir().join(format!("opal-folder-stats-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write(&root, "library.opal-library", 10);
        write(&root, "songs/amazing-grace.opal", 100);
        write(&root, "songs/be-thou-my-vision.opal", 100);
        write(
            &root,
            "songs/amazing-grace.opal.files/Backing track.mp3",
            1000,
        );
        write(&root, "media/2026/12/sunrise-loop.opal", 50);
        write(&root, "media/2026/12/Sunrise loop.mp4", 5000);
        write(
            &root,
            ".history/0193/2026-12-08T09-14-03Z--3f9a1c2e.opal",
            90,
        );
        write(&root, ".trash/2026-12-01/songs/old.opal", 80);
        write(&root, "services/sunday.opal", 70);
        write(&root, "bibles/kjv.opal-bible", 4000);

        let stats = folder_stats(&root).unwrap();
        // Two songs and a media item; not the kept version, the trashed
        // item, the old services folder or the Bible.
        assert_eq!(stats.items, 3);
        assert_eq!(
            stats.bytes,
            10 + 100 + 100 + 1000 + 50 + 5000 + 90 + 80 + 70 + 4000
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_empty_folder_has_nothing() {
        let root =
            std::env::temp_dir().join(format!("opal-folder-stats-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        assert_eq!(folder_stats(&root).unwrap(), FolderStats::default());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_folder_fails() {
        let root =
            std::env::temp_dir().join(format!("opal-folder-stats-missing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        assert!(folder_stats(&root).is_err());
        let file = root.with_extension("txt");
        fs::write(&file, b"x").unwrap();
        assert!(folder_stats(&file).is_err());
        let _ = fs::remove_file(&file);
    }

    #[cfg(unix)]
    #[test]
    fn links_out_of_the_folder_are_not_followed() {
        let base =
            std::env::temp_dir().join(format!("opal-folder-stats-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("library");
        write(&root, "songs/a.opal", 10);
        write(&base, "elsewhere/big.mp4", 10_000);
        write(&base, "elsewhere/b.opal", 10);
        std::os::unix::fs::symlink(base.join("elsewhere"), root.join("linked")).unwrap();
        let stats = folder_stats(&root).unwrap();
        assert_eq!(
            stats,
            FolderStats {
                items: 1,
                bytes: 10
            }
        );
        let _ = fs::remove_dir_all(&base);
    }
}
