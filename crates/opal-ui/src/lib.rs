//! The operator interface, built with Slint.
//!
//! The Slint files and the code generated from them live in
//! `opal-ui-slint`, so that changing the Rust here doesn't compile that code
//! again; everything it exports is re-exported here.

pub use opal_ui_slint::*;

pub mod docking;
pub mod editing;
pub mod icons;
pub mod layouts;
mod menu_lines;
pub mod motion;
pub mod open_documents;
pub mod operator;
pub mod palette;
pub mod pickers;
mod printing;
#[cfg(target_os = "windows")]
mod reveal;
pub mod save_dialog;
pub mod shortcuts;
pub mod spelling;
pub mod text;
pub mod wgpu_bridge;
pub mod words;

/// Whether Opal draws its menus (the menu bar and every right-click menu)
/// as Windows 11's own apps draw theirs, rather than with Slint's own. True on
/// Windows; set it to false to go back to Slint's menus, which draw the
/// same lists.
pub const OWN_MENUS: bool = cfg!(target_os = "windows");

/// The interface's font, for each window's `TypeScale.family`: Segoe UI
/// Variable on Windows, Fluent's font, which Slint wouldn't choose by
/// itself; elsewhere empty, for the system's own (SF Pro on macOS, the
/// desktop's font on Linux). Where the named font isn't installed (Windows
/// 10), Slint falls back to the system's.
#[must_use]
pub fn interface_font() -> &'static str {
    if cfg!(windows) {
        "Segoe UI Variable Text"
    } else {
        ""
    }
}
