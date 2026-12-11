//! Where Opal keeps its settings, data and caches on this computer.
//!
//! Every Opal crate asks this one for its folders, so they all agree. The
//! folders are named after the identifier `net.tbcproductions.OpalPresenter`
//! ([`QUALIFIER`], [`ORGANISATION`], [`APPLICATION`]):
//!
//! | | macOS | Windows | Linux |
//! |---|---|---|---|
//! | settings | `~/Library/Application Support/net.tbcproductions.OpalPresenter` | `%APPDATA%\tbcproductions\OpalPresenter\config` | `~/.config/opalpresenter` |
//! | data | `~/Library/Application Support/net.tbcproductions.OpalPresenter` | `%APPDATA%\tbcproductions\OpalPresenter\data` | `~/.local/share/opalpresenter` |
//! | caches | `~/Library/Caches/net.tbcproductions.OpalPresenter` | `%LOCALAPPDATA%\tbcproductions\OpalPresenter\cache` | `~/.cache/opalpresenter` |
//!
//! `OPAL_CONFIG_DIR`, `OPAL_DATA_DIR` and `OPAL_CACHE_DIR` replace them, for
//! tests and portable set-ups.
//!
//! Early builds used the bare name "Opal Presenter". [`migrate_settings`]
//! moves Opal's own files out of it once; nothing else there is touched.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The first part of Opal's identifier.
pub const QUALIFIER: &str = "net";
/// The organisation part of Opal's identifier.
pub const ORGANISATION: &str = "tbcproductions";
/// The application part of Opal's identifier.
pub const APPLICATION: &str = "OpalPresenter";

/// Replaces the settings folder.
pub const CONFIG_DIR_VARIABLE: &str = "OPAL_CONFIG_DIR";
/// Replaces the data folder.
pub const DATA_DIR_VARIABLE: &str = "OPAL_DATA_DIR";
/// Replaces the cache folder.
pub const CACHE_DIR_VARIABLE: &str = "OPAL_CACHE_DIR";

/// The settings Opal keeps in the settings folder, which
/// [`migrate_settings`] moves from the old location.
pub const SETTINGS_FILES: [&str; 3] = ["layouts.json", "mcp-local.json", "mcp-tokens.json"];

fn project() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from(QUALIFIER, ORGANISATION, APPLICATION)
}

fn from_variable(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// The settings folder (saved layouts, MCP tokens).
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    from_variable(CONFIG_DIR_VARIABLE).or_else(|| project().map(|p| p.config_dir().to_owned()))
}

/// The user's Documents folder, where services are saved unless another
/// folder is chosen.
#[must_use]
pub fn documents_dir() -> Option<PathBuf> {
    directories::UserDirs::new().and_then(|dirs| dirs.document_dir().map(Path::to_path_buf))
}

/// The data folder, for things Opal keeps that are not settings.
#[must_use]
pub fn data_dir() -> Option<PathBuf> {
    from_variable(DATA_DIR_VARIABLE).or_else(|| project().map(|p| p.data_dir().to_owned()))
}

/// The cache folder. Anything here can be deleted and rebuilt.
#[must_use]
pub fn cache_dir() -> Option<PathBuf> {
    from_variable(CACHE_DIR_VARIABLE).or_else(|| project().map(|p| p.cache_dir().to_owned()))
}

/// Where libraries' caches go (the search index and what start-up found),
/// one folder per library id. Never inside a library folder.
#[must_use]
pub fn library_cache_dir() -> Option<PathBuf> {
    cache_dir().map(|dir| dir.join("libraries"))
}

/// OpenLP's data folder on this computer, when it has one: where its
/// songs, Bibles, themes and media are kept (`~/Library/Application
/// Support/openlp/Data` on macOS, `%APPDATA%\openlp\data` on Windows,
/// `~/.local/share/openlp` on Linux). For offering to import them.
#[must_use]
pub fn openlp_data_dir() -> Option<PathBuf> {
    let base = directories::BaseDirs::new()?;
    let folder = if cfg!(target_os = "macos") {
        base.data_dir().join("openlp").join("Data")
    } else if cfg!(windows) {
        base.data_dir().join("openlp").join("data")
    } else {
        base.data_dir().join("openlp")
    };
    folder.is_dir().then_some(folder)
}

/// The settings folder early builds used.
fn old_config_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "Opal Presenter").map(|p| p.config_dir().to_owned())
}

/// What [`migrate_settings`] did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Migration {
    /// Files moved to the new settings folder.
    pub moved: Vec<&'static str>,
    /// Files left where they were, and why.
    pub left: Vec<(&'static str, Left)>,
}

/// Why a file was not moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Left {
    /// The new folder already has one.
    AlreadyMoved,
    /// The file is not one of Opal's (it could belong to another app that
    /// shares the old folder).
    NotOpals,
    /// Reading or writing failed.
    Failed(String),
}

/// Moves Opal's settings from the folder early builds used to
/// [`config_dir`], once.
///
/// Only the files in [`SETTINGS_FILES`] are moved, only when they are
/// recognisably Opal's, and only when the new folder does not have them yet.
/// Nothing else in the old folder is read, changed or deleted. Does nothing
/// when `OPAL_CONFIG_DIR` is set or the two folders are the same (as on
/// Linux).
#[must_use]
pub fn migrate_settings() -> Migration {
    if from_variable(CONFIG_DIR_VARIABLE).is_some() {
        return Migration::default();
    }
    match (old_config_dir(), config_dir()) {
        (Some(old), Some(new)) => migrate_settings_between(&old, &new),
        _ => Migration::default(),
    }
}

/// [`migrate_settings`] between two given folders.
#[must_use]
pub fn migrate_settings_between(old: &Path, new: &Path) -> Migration {
    let mut migration = Migration::default();
    if old == new || !old.is_dir() {
        return migration;
    }
    // On disks that ignore case, the "old" folder may be the new one.
    if let (Ok(a), Ok(b)) = (old.canonicalize(), new.canonicalize())
        && a == b
    {
        return migration;
    }
    for name in SETTINGS_FILES {
        let from = old.join(name);
        let Ok(bytes) = fs::read(&from) else {
            continue;
        };
        let to = new.join(name);
        if to.exists() {
            migration.left.push((name, Left::AlreadyMoved));
            continue;
        }
        if !is_opals(name, &bytes) {
            migration.left.push((name, Left::NotOpals));
            continue;
        }
        match move_file(&from, &to, &bytes) {
            Ok(()) => migration.moved.push(name),
            Err(error) => migration.left.push((name, Left::Failed(error.to_string()))),
        }
    }
    migration
}

/// Whether `bytes` look like Opal's own file called `name`.
fn is_opals(name: &str, bytes: &[u8]) -> bool {
    let Ok(serde_json::Value::Object(doc)) = serde_json::from_slice(bytes) else {
        return false;
    };
    match name {
        "layouts.json" => doc.get("format").and_then(|f| f.as_str()) == Some("opal.layouts"),
        "mcp-local.json" => {
            doc.get("token").is_some_and(serde_json::Value::is_string)
                && doc.get("url").is_some_and(serde_json::Value::is_string)
        }
        "mcp-tokens.json" => {
            doc.get("version").is_some_and(serde_json::Value::is_u64)
                && doc
                    .get("tokens")
                    .and_then(|t| t.as_array())
                    .is_some_and(|tokens| tokens.iter().all(|t| t.get("sha256").is_some()))
        }
        _ => false,
    }
}

/// Copies `bytes` to `to` (through a temporary file, keeping the original's
/// permissions), then removes `from`.
fn move_file(from: &Path, to: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = to.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(
        ".{}.moving",
        to.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("settings")
    ));
    let mut file = fs::File::create(&temp)?;
    io::Write::write_all(&mut file, bytes)?;
    // Flushed through the handle that wrote it: Windows cannot flush a
    // handle opened only for reading.
    file.sync_all()?;
    drop(file);
    if let Ok(metadata) = fs::metadata(from) {
        fs::set_permissions(&temp, metadata.permissions())?;
    }
    if let Err(error) = fs::rename(&temp, to) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    fs::remove_file(from)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::{Left, migrate_settings_between};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "opal-dirs-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const LAYOUTS: &str = r#"{"format": "opal.layouts", "version": 1, "layouts": {}}"#;
    const LOCAL: &str = r#"{"url": "http://127.0.0.1:7311/mcp", "events_url": "x", "token": "t"}"#;
    const TOKENS: &str = r#"{"version": 1, "tokens": [{"id": "local", "sha256": "ab"}]}"#;

    #[test]
    fn moves_opals_files_once_and_leaves_everything_else() {
        let root = temp("move");
        let old = root.join("old");
        let new = root.join("new");
        fs::create_dir_all(old.join("Data")).unwrap();
        fs::write(old.join("layouts.json"), LAYOUTS).unwrap();
        fs::write(old.join("mcp-local.json"), LOCAL).unwrap();
        fs::write(old.join("mcp-tokens.json"), TOKENS).unwrap();
        fs::write(old.join("opal-presenter.log"), "the other app's log").unwrap();
        fs::write(old.join("Data/songs.sqlite"), "the other app's data").unwrap();

        let migration = migrate_settings_between(&old, &new);
        assert_eq!(
            migration.moved,
            ["layouts.json", "mcp-local.json", "mcp-tokens.json"]
        );
        assert_eq!(
            fs::read_to_string(new.join("layouts.json")).unwrap(),
            LAYOUTS
        );
        assert!(!old.join("layouts.json").exists());
        assert!(old.join("opal-presenter.log").exists());
        assert!(old.join("Data/songs.sqlite").exists());
        let mut left: Vec<_> = fs::read_dir(&new)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left.len(), 3, "no temporary files are left: {left:?}");

        // Running again finds nothing to move.
        let again = migrate_settings_between(&old, &new);
        assert_eq!(again, super::Migration::default());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn leaves_files_that_are_not_opals_or_already_moved() {
        let root = temp("leave");
        let old = root.join("old");
        let new = root.join("new");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.join("layouts.json"), r#"{"windows": []}"#).unwrap();
        fs::write(old.join("mcp-local.json"), LOCAL).unwrap();
        fs::write(new.join("mcp-local.json"), "newer").unwrap();

        let migration = migrate_settings_between(&old, &new);
        assert_eq!(migration.moved, Vec::<&str>::new());
        assert_eq!(
            migration.left,
            [
                ("layouts.json", Left::NotOpals),
                ("mcp-local.json", Left::AlreadyMoved)
            ]
        );
        assert!(old.join("layouts.json").exists());
        assert!(old.join("mcp-local.json").exists());
        assert_eq!(
            fs::read_to_string(new.join("mcp-local.json")).unwrap(),
            "newer"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn the_same_folder_is_left_alone() {
        let root = temp("same");
        fs::write(root.join("layouts.json"), LAYOUTS).unwrap();
        let migration = migrate_settings_between(&root, &root);
        assert_eq!(migration, super::Migration::default());
        assert!(root.join("layouts.json").exists());
        let _ = fs::remove_dir_all(root);
    }
}
