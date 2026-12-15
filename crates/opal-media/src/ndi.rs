//! NDI: whether this computer has the NDI runtime, and whether Opal can
//! send and receive NDI here.
//!
//! The runtime is installed by the person, never with Opal. It is loaded
//! here only to read its version; GStreamer's NDI plugin loads it again to
//! send and receive. Once found, it stays loaded.

#![allow(unsafe_code)]

use std::ffi::{CStr, c_char};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether NDI is on in Opal's settings: NDI sources play only then.
static ON: AtomicBool = AtomicBool::new(false);

/// Sets whether NDI is on, as Opal's settings say. Until it is set, NDI
/// sources don't play.
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Whether NDI is on ([`set_on`]).
#[must_use]
pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The runtime's version once found. Until then, each call looks again,
/// so a runtime installed while Opal runs is found.
static FOUND: OnceLock<String> = OnceLock::new();

/// The NDI runtime's version, such as `6.2.1`, or `None` when it isn't
/// installed.
#[must_use]
pub fn runtime_version() -> Option<String> {
    if let Some(version) = FOUND.get() {
        return Some(version.clone());
    }
    let version = candidates()
        .into_iter()
        .find_map(|path| version_of(&path))?;
    Some(FOUND.get_or_init(|| version).clone())
}

/// Whether Opal can send and receive NDI here: it plays video, and
/// GStreamer's NDI plugin is there. The plugin loads only when it finds
/// the runtime.
#[must_use]
pub fn ready() -> bool {
    #[cfg(feature = "gstreamer")]
    {
        crate::gst::has_ndi()
    }
    #[cfg(not(feature = "gstreamer"))]
    {
        false
    }
}

/// The folder the runtime was installed in, when it is somewhere GStreamer's
/// NDI plugin doesn't look by itself (such as the SDK's folder on macOS)
/// and `NDI_RUNTIME_DIR_V6` doesn't name it. Opal sets that variable to it
/// before GStreamer starts. Only looks for the file: nothing is loaded.
#[must_use]
pub fn runtime_folder() -> Option<PathBuf> {
    if std::env::var_os("NDI_RUNTIME_DIR_V6").is_some() {
        return None;
    }
    unusual_places()
        .into_iter()
        .find(|path| path.is_file())
        .and_then(|path| path.parent().map(PathBuf::from))
}

/// Where NDI's installers put the runtime that GStreamer's plugin doesn't
/// look in by itself.
fn unusual_places() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        vec![PathBuf::from(
            "/Library/NDI SDK for Apple/lib/macOS/libndi.dylib",
        )]
    } else {
        Vec::new()
    }
}

/// The runtime library's file name on this system.
fn library_names() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &["libndi.dylib"]
    } else if cfg!(windows) {
        &["Processing.NDI.Lib.x64.dll"]
    } else {
        &["libndi.so.6", "libndi.so.5"]
    }
}

/// Where to look, in order: the folders NDI's own installers name in
/// `NDI_RUNTIME_DIR_V6` (or `_V5`), where the installer for this system
/// puts it, then the system's own search.
fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for variable in ["NDI_RUNTIME_DIR_V6", "NDI_RUNTIME_DIR_V5"] {
        if let Some(folder) = std::env::var_os(variable) {
            let folder = PathBuf::from(folder);
            paths.extend(library_names().iter().map(|name| folder.join(name)));
        }
    }
    if cfg!(target_os = "macos") {
        paths.push(PathBuf::from("/usr/local/lib/libndi.dylib"));
    }
    paths.extend(unusual_places());
    paths.extend(library_names().iter().map(PathBuf::from));
    paths
}

/// Loads the library at `path` and asks its version. A library that loads
/// is kept loaded.
fn version_of(path: &PathBuf) -> Option<String> {
    // SAFETY: loading the NDI runtime runs only its own initialisers, which
    // NDI documents as safe to load at run time.
    let library = unsafe { libloading::Library::new(path) }.ok()?;
    // SAFETY: `NDIlib_version` takes nothing and returns a static C string,
    // as NDI's headers declare it.
    let text = unsafe {
        let version = library
            .get::<unsafe extern "C" fn() -> *const c_char>(b"NDIlib_version\0")
            .ok()?;
        let text = version();
        if text.is_null() {
            return None;
        }
        CStr::from_ptr(text).to_string_lossy().into_owned()
    };
    // Kept loaded: unloading a library with C++ statics isn't safe
    // everywhere, and GStreamer's plugin uses it again.
    std::mem::forget(library);
    Some(version_number(&text))
}

/// The version number from what `NDIlib_version` says, such as
/// `NDI SDK APPLE 10:42:31 Mar 12 2025 6.2.1.0` → `6.2.1`: its last word,
/// without a trailing `.0`.
fn version_number(text: &str) -> String {
    let last = text.split_whitespace().last().unwrap_or(text);
    let parts: Vec<&str> = last.split('.').collect();
    if parts.len() == 4 && parts[3] == "0" {
        parts[..3].join(".")
    } else {
        last.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_number_is_the_last_word() {
        assert_eq!(
            version_number("NDI SDK APPLE 10:42:31 Mar 12 2025 6.2.1.0"),
            "6.2.1"
        );
        assert_eq!(version_number("NDI SDK LINUX 6.0.1"), "6.0.1");
        assert_eq!(version_number("6.1.0.3"), "6.1.0.3");
    }

    #[test]
    fn looks_in_the_runtime_folders_first() {
        let paths = candidates();
        let last = paths.last().unwrap();
        assert_eq!(last.components().count(), 1, "the system's own search last");
    }
}
