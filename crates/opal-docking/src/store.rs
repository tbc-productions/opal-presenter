//! Saved layouts, one per arrangement of screens.
//!
//! Layouts live in `layouts.json` in the app's configuration directory (never
//! in a library folder). The file is versioned, keeps fields it does not
//! understand, and is written atomically. A layout is saved for each screen
//! arrangement, so plugging in the projector brings back the layout used with
//! it last time.
//!
//! ```json
//! {
//!   "format": "opal.layouts",
//!   "version": 1,
//!   "layouts": {
//!     "1512x982@2(0,0)": {
//!       "screens": [{ "x": 0, "y": 0, "width": 3024, "height": 1964, "scale": 2.0 }],
//!       "last_used": 3,
//!       "layout": { "root": { "kind": "split", "...": "..." } }
//!     }
//!   }
//! }
//! ```

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::tree::{Extra, Layout, PanelId};

/// The `format` value of a layouts file.
pub const FORMAT: &str = "opal.layouts";

/// The newest layouts file version this build reads and writes.
pub const VERSION: u32 = 1;

/// The file name inside the configuration directory.
pub const FILE_NAME: &str = "layouts.json";

/// Environment variable that overrides the configuration directory, for
/// tests and portable set-ups.
pub const CONFIG_DIR_VARIABLE: &str = opal_dirs::CONFIG_DIR_VARIABLE;

/// One connected screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    /// The name the system gives the screen, if any. Shown to people only;
    /// it is not part of the key because names are not always stable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Left edge in the desktop, in physical pixels.
    pub x: i32,
    /// Top edge in the desktop, in physical pixels.
    pub y: i32,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// Scale factor (2.0 on a typical Retina display).
    pub scale: f64,
    /// Fields from newer versions.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Screen {
    /// Describes a screen.
    #[must_use]
    pub fn new(name: Option<String>, x: i32, y: i32, width: u32, height: u32, scale: f64) -> Self {
        Self {
            name,
            x,
            y,
            width,
            height,
            scale,
            extra: Extra::new(),
        }
    }
}

/// The set of connected screens, which decides which saved layout is used.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenArrangement {
    screens: Vec<Screen>,
}

impl ScreenArrangement {
    /// Describes the connected screens, in any order.
    #[must_use]
    pub fn new(mut screens: Vec<Screen>) -> Self {
        screens.sort_by_key(|screen| (screen.x, screen.y, screen.width, screen.height));
        Self { screens }
    }

    /// The screens, left to right.
    #[must_use]
    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }

    /// A readable key such as `1512x982@2(0,0)+1920x1080@1(3024,0)`: each
    /// screen's size in logical pixels, scale and position, left to right.
    #[must_use]
    pub fn key(&self) -> String {
        if self.screens.is_empty() {
            return "unknown".to_owned();
        }
        let mut key = String::new();
        for (index, screen) in self.screens.iter().enumerate() {
            if index > 0 {
                key.push('+');
            }
            let scale = if screen.scale.is_finite() && screen.scale > 0.0 {
                screen.scale
            } else {
                1.0
            };
            let width = (f64::from(screen.width) / scale).round();
            let height = (f64::from(screen.height) / scale).round();
            let _ = write!(key, "{width}x{height}@{scale}({},{})", screen.x, screen.y);
        }
        key
    }
}

/// One saved layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedLayout {
    /// The screens it was saved for, so people can tell layouts apart.
    #[serde(default)]
    pub screens: Vec<Screen>,
    /// Higher is more recent. Used to pick a layout for a new arrangement.
    #[serde(default)]
    pub last_used: u64,
    /// The layout.
    pub layout: Layout,
    /// Fields from newer versions.
    #[serde(flatten)]
    pub extra: Extra,
}

/// The contents of `layouts.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutFile {
    /// Always [`FORMAT`].
    pub format: String,
    /// The file version.
    pub version: u32,
    /// Saved layouts by [`ScreenArrangement::key`].
    #[serde(default)]
    pub layouts: BTreeMap<String, SavedLayout>,
    /// Fields from newer versions.
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for LayoutFile {
    fn default() -> Self {
        Self {
            format: FORMAT.to_owned(),
            version: VERSION,
            layouts: BTreeMap::new(),
            extra: Extra::new(),
        }
    }
}

/// Why the layouts file could not be read or written.
#[derive(Debug)]
pub enum StoreError {
    /// Reading or writing failed.
    Io(io::Error),
    /// The file is not a layouts file this version understands.
    Unreadable(String),
    /// The file was written by a newer version of Opal. It is left alone.
    NewerVersion(u32),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Unreadable(reason) => write!(f, "the layouts file is unreadable: {reason}"),
            Self::NewerVersion(version) => write!(
                f,
                "the layouts file is version {version}, newer than this version of Opal ({VERSION})"
            ),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Parses a layouts file.
pub fn parse(text: &str) -> Result<LayoutFile, StoreError> {
    #[derive(Deserialize)]
    struct Header {
        format: Option<String>,
        version: Option<u32>,
    }
    let header: Header =
        serde_json::from_str(text).map_err(|error| StoreError::Unreadable(error.to_string()))?;
    if header.format.as_deref() != Some(FORMAT) {
        return Err(StoreError::Unreadable(format!(
            "expected format `{FORMAT}`"
        )));
    }
    match header.version {
        Some(version) if version > VERSION => return Err(StoreError::NewerVersion(version)),
        Some(_) => {}
        None => return Err(StoreError::Unreadable("no version".to_owned())),
    }
    let mut file: LayoutFile =
        serde_json::from_str(text).map_err(|error| StoreError::Unreadable(error.to_string()))?;
    for saved in file.layouts.values_mut() {
        saved.layout.normalise();
    }
    Ok(file)
}

/// Saved layouts backed by a file.
#[derive(Debug)]
pub struct LayoutStore {
    path: PathBuf,
    file: LayoutFile,
    on_disk: OnDisk,
}

/// What was found on disk when the store was opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OnDisk {
    /// Nothing, or a file this version read.
    Readable,
    /// A damaged file: set aside (not deleted) on the first save.
    Damaged,
    /// A file from a newer version: never overwritten.
    Newer(u32),
}

impl LayoutStore {
    /// Where layouts are kept: `layouts.json` in the directory named by
    /// `OPAL_CONFIG_DIR` if set, otherwise in the platform's configuration
    /// directory for Opal Presenter.
    #[must_use]
    pub fn default_path() -> Option<PathBuf> {
        opal_dirs::config_dir().map(|dir| dir.join(FILE_NAME))
    }

    /// Opens the layouts at `path`. Never fails: a missing file gives an
    /// empty store, and an unreadable or newer file gives an empty store
    /// along with the reason. A damaged file is renamed to
    /// `layouts.unreadable.json` on the first save; a newer version's file is
    /// never overwritten.
    #[must_use]
    pub fn open(path: impl Into<PathBuf>) -> (Self, Option<StoreError>) {
        let path = path.into();
        let result = match std::fs::read_to_string(&path) {
            Ok(text) => parse(&text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(LayoutFile::default()),
            Err(error) => Err(StoreError::Io(error)),
        };
        match result {
            Ok(file) => (
                Self {
                    path,
                    file,
                    on_disk: OnDisk::Readable,
                },
                None,
            ),
            Err(error) => {
                let on_disk = match error {
                    StoreError::NewerVersion(version) => OnDisk::Newer(version),
                    _ => OnDisk::Damaged,
                };
                (
                    Self {
                        path,
                        file: LayoutFile::default(),
                        on_disk,
                    },
                    Some(error),
                )
            }
        }
    }

    /// The file's path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The parsed file.
    #[must_use]
    pub fn file(&self) -> &LayoutFile {
        &self.file
    }

    /// The layout to use with `screens`: the one saved for that arrangement,
    /// or else the most recently used one, or else `default`. The result is
    /// reconciled with `known`, so it shows exactly the panels this version
    /// offers.
    #[must_use]
    pub fn layout_for(
        &self,
        screens: &ScreenArrangement,
        known: &[PanelId],
        default: &Layout,
    ) -> Layout {
        let saved = self.file.layouts.get(&screens.key()).or_else(|| {
            self.file
                .layouts
                .values()
                .max_by_key(|saved| saved.last_used)
        });
        saved
            .map_or_else(|| default.clone(), |saved| saved.layout.clone())
            .reconcile(known, default)
    }

    /// Records `layout` as the one for `screens`. Call [`Self::save`] to
    /// write it.
    pub fn remember(&mut self, screens: &ScreenArrangement, layout: &Layout) {
        let last_used = self
            .file
            .layouts
            .values()
            .map(|saved| saved.last_used)
            .max()
            .unwrap_or(0)
            + 1;
        let entry = self
            .file
            .layouts
            .entry(screens.key())
            .or_insert_with(|| SavedLayout {
                screens: Vec::new(),
                last_used: 0,
                layout: Layout::default(),
                extra: Extra::new(),
            });
        entry.screens = screens.screens().to_vec();
        entry.last_used = last_used;
        entry.layout = layout.clone();
    }

    /// Writes the file atomically. Refuses if the file on disk is from a
    /// newer version of Opal, and first sets a damaged file aside.
    pub fn save(&mut self) -> Result<(), StoreError> {
        match self.on_disk {
            OnDisk::Newer(version) => return Err(StoreError::NewerVersion(version)),
            OnDisk::Damaged => {
                let aside = self.path.with_file_name("layouts.unreadable.json");
                match std::fs::rename(&self.path, aside) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(StoreError::Io(error)),
                }
                self.on_disk = OnDisk::Readable;
            }
            OnDisk::Readable => {}
        }
        let mut text = serde_json::to_string_pretty(&self.file)
            .map_err(|error| StoreError::Unreadable(error.to_string()))?;
        text.push('\n');
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut temporary = self.path.clone().into_os_string();
        temporary.push(".tmp");
        let temporary = PathBuf::from(temporary);
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, &self.path)?;
        Ok(())
    }
}
