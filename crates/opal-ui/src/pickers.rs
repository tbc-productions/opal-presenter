//! The system's file and folder pickers (through `rfd`), attached to the
//! operator window or the editor window. They only choose a path: what is done with it is a
//! command on the bus, like everything else.
//!
//! The pickers are asynchronous, so the window (and the outputs) carry on
//! while one is open. Await them on Slint's event loop.

use std::path::PathBuf;

use slint::ComponentHandle;

/// Asks for a folder. `None` if the picker was cancelled.
pub async fn folder(window: &impl ComponentHandle, title: &str) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .set_parent(&window.window().window_handle())
        .pick_folder()
        .await
        .map(|handle| handle.path().to_path_buf())
}

/// Asks for a folder, starting in `start` when given.
pub async fn folder_from(
    window: &impl ComponentHandle,
    title: &str,
    start: Option<&std::path::Path>,
) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(title)
        .set_parent(&window.window().window_handle());
    if let Some(start) = start {
        dialog = dialog.set_directory(start);
    }
    dialog
        .pick_folder()
        .await
        .map(|handle| handle.path().to_path_buf())
}

/// Asks for a file with one of `extensions`, described as `kind` ("Opal
/// packs").
pub async fn open_file(
    window: &impl ComponentHandle,
    title: &str,
    kind: &str,
    extensions: &[&str],
) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(kind, extensions)
        .set_parent(&window.window().window_handle())
        .pick_file()
        .await
        .map(|handle| handle.path().to_path_buf())
}

/// Asks for any files, of any kind, such as songs from another program
/// (some of which have no extension).
pub async fn open_any_files(window: &impl ComponentHandle, title: &str) -> Vec<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .set_parent(&window.window().window_handle())
        .pick_files()
        .await
        .unwrap_or_default()
        .iter()
        .map(|handle| handle.path().to_path_buf())
        .collect()
}

/// Asks for one or more files with one of `extensions`. Empty if the
/// picker was cancelled.
pub async fn open_files(
    window: &impl ComponentHandle,
    title: &str,
    kind: &str,
    extensions: &[&str],
) -> Vec<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(kind, extensions)
        .set_parent(&window.window().window_handle())
        .pick_files()
        .await
        .unwrap_or_default()
        .iter()
        .map(|handle| handle.path().to_path_buf())
        .collect()
}

/// Asks where to save a file, suggesting `name`.
pub async fn save_file(
    window: &impl ComponentHandle,
    title: &str,
    kind: &str,
    extensions: &[&str],
    name: &str,
) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(kind, extensions)
        .set_file_name(name)
        .set_parent(&window.window().window_handle())
        .save_file()
        .await
        .map(|handle| handle.path().to_path_buf())
}

/// Asks for a file with one of `extensions`, starting in `folder`.
pub async fn open_file_in(
    window: &impl ComponentHandle,
    title: &str,
    kind: &str,
    extensions: &[&str],
    folder: Option<&std::path::Path>,
) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(kind, extensions)
        .set_parent(&window.window().window_handle());
    if let Some(folder) = folder {
        dialog = dialog.set_directory(folder);
    }
    dialog
        .pick_file()
        .await
        .map(|handle| handle.path().to_path_buf())
}

/// Asks where to save a file, suggesting `name` in `folder`.
pub async fn save_file_in(
    window: &impl ComponentHandle,
    title: &str,
    kind: &str,
    extensions: &[&str],
    name: &str,
    folder: Option<&std::path::Path>,
) -> Option<PathBuf> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(title)
        .add_filter(kind, extensions)
        .set_file_name(name)
        .set_parent(&window.window().window_handle());
    if let Some(folder) = folder {
        dialog = dialog.set_directory(folder);
    }
    dialog
        .save_file()
        .await
        .map(|handle| handle.path().to_path_buf())
}

/// The core's files port: shows a file in Finder, File Explorer or the
/// desktop's file manager, selected, opens files in other apps, and shows
/// the user guide in its window.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemFiles;

impl opal_core::ports::FilesPort for SystemFiles {
    fn reveal(&self, path: &std::path::Path) -> Result<(), String> {
        reveal(&[path])
    }

    fn reveal_all(&self, paths: &[std::path::PathBuf]) -> Result<(), String> {
        for group in opal_core::ports::folder_groups(paths) {
            reveal(&group)?;
        }
        Ok(())
    }

    fn open(&self, path: &std::path::Path) -> Result<(), String> {
        open_in_system(path)
    }

    /// With the computer's print dialog, on the window thread; this waits
    /// for it (a blocking thread of the core's).
    fn print(&self, path: &std::path::Path, title: &str) -> Result<(), String> {
        let (path, title) = (path.to_path_buf(), title.to_owned());
        let (done, result) = std::sync::mpsc::channel();
        slint::invoke_from_event_loop(move || {
            let _ = done.send(crate::printing::print_pdf(&path, &title));
        })
        .map_err(|error| format!("the print dialog couldn't be opened: {error}"))?;
        result
            .recv()
            .map_err(|_| "the print dialog closed before it opened".to_owned())?
    }

    /// In the guide's own window, where there is a web view; in the
    /// browser elsewhere.
    fn show_user_guide(&self, path: &std::path::Path) -> Result<(), String> {
        if !opal_web::AVAILABLE {
            return open_in_system(path);
        }
        let page = path.to_path_buf();
        slint::invoke_from_event_loop(move || crate::operator::show_user_guide(page))
            .map_err(|error| format!("the guide window couldn't be opened: {error}"))
    }
}

/// Shows `paths` (all in one folder) in Finder, selected.
#[cfg(target_os = "macos")]
fn reveal(paths: &[&std::path::Path]) -> Result<(), String> {
    std::process::Command::new("open")
        .arg("-R")
        .args(paths)
        .spawn()
        .map(drop)
        .map_err(|error| format!("Finder could not be opened: {error}"))
}

/// Shows the first of `paths` (all in one folder) in File Explorer,
/// selected: Explorer selects one file from the command line.
#[cfg(target_os = "windows")]
fn reveal(paths: &[&std::path::Path]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let Some(path) = paths.first() else {
        return Ok(());
    };
    // Explorer reads `/select,"path"` itself, so it is passed as written.
    std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(drop)
        .map_err(|error| format!("File Explorer could not be opened: {error}"))
}

/// Shows `paths` (all in one folder) selected in the desktop's file
/// manager, through the freedesktop `FileManager1` interface; without one,
/// opens their folder.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn reveal(paths: &[&std::path::Path]) -> Result<(), String> {
    let Some(path) = paths.first() else {
        return Ok(());
    };
    // Commas separate the items; `file_uri` escapes any in a path.
    let uris: Vec<String> = paths.iter().map(|path| file_uri(path)).collect();
    let shown = std::process::Command::new("dbus-send")
        .args([
            "--session",
            "--dest=org.freedesktop.FileManager1",
            "--type=method_call",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
        ])
        .arg(format!("array:string:{}", uris.join(",")))
        .arg("string:")
        .status()
        .is_ok_and(|status| status.success());
    if shown {
        return Ok(());
    }
    let folder = path.parent().unwrap_or(path);
    std::process::Command::new("xdg-open")
        .arg(folder)
        .spawn()
        .map(drop)
        .map_err(|error| format!("the file manager could not be opened: {error}"))
}

/// `path` as a `file://` address, with anything but letters, digits and
/// `-._~/` escaped.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn file_uri(path: &std::path::Path) -> String {
    use std::fmt::Write;
    use std::os::unix::ffi::OsStrExt;
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// Opens `path` with the program the system uses for it, such as a PDF
/// viewer, which can print it. Problems are only logged: the file is
/// already saved.
pub fn open_with_system(path: &std::path::Path) {
    if let Err(error) = open_in_system(path) {
        eprintln!("[opal-ui] could not open {}: {error}", path.display());
    }
}

/// Opens `path` with the program the system uses for it: a PDF viewer for
/// a PDF, the web browser for an HTML page.
pub(crate) fn open_in_system(path: &std::path::Path) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map(drop)
        .map_err(|error| format!("the computer couldn't open it: {error}"))
}
