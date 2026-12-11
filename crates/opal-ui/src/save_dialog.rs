//! A save dialog with one checkbox under it, such as “Include media” in
//! Save service as…. `rfd` can't add controls to the system's dialogs, so
//! each platform's own is used here:
//!
//! - macOS: `NSSavePanel`, as a sheet on the window, with the checkbox in
//!   its accessory view.
//! - Windows: the common item dialog (`IFileSaveDialog`), with the checkbox
//!   added through `IFileDialogCustomize`. It runs on a thread of its own,
//!   as `rfd`'s does, so the window keeps drawing.
//! - Linux and the BSDs: the desktop portal's `SaveFile`, with the checkbox
//!   as a choice that has no options (which the portal shows as a
//!   checkbox), over D-Bus on a thread of its own.
//!
//! Like the pickers, it only chooses: what is done with the path is a
//! command on the bus.

use std::path::{Path, PathBuf};

use slint::ComponentHandle;

/// What the save dialog shows.
#[derive(Debug, Clone, Copy)]
pub struct SaveWithCheckbox<'a> {
    /// The dialog's title.
    pub title: &'a str,
    /// The kind of file, for the file type list ("Opal services").
    pub kind: &'a str,
    /// The file's extension, without the dot.
    pub extension: &'a str,
    /// The suggested file name, with its extension.
    pub name: &'a str,
    /// The folder the dialog starts in.
    pub folder: Option<&'a Path>,
    /// The checkbox's label.
    pub checkbox: &'a str,
    /// Whether the checkbox starts ticked.
    pub checked: bool,
}

/// Asks where to save a file, with a checkbox under the file list.
/// Returns the path and whether the box was ticked, or `None` if the
/// dialog was cancelled (or couldn't be shown).
pub async fn save_file_with_checkbox(
    window: &impl ComponentHandle,
    request: SaveWithCheckbox<'_>,
) -> Option<(PathBuf, bool)> {
    platform::run(window.window(), request).await
}

#[cfg(target_os = "macos")]
mod platform {
    // Creating AppKit objects and sending them messages is unsafe in
    // objc2; this runs on Slint's event loop, on the main thread.
    #![allow(unsafe_code)]

    use std::cell::Cell;
    use std::path::PathBuf;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSButton, NSControlStateValueOff, NSControlStateValueOn, NSModalResponse,
        NSModalResponseOK, NSSavePanel, NSView, NSWindow,
    };
    use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    use super::SaveWithCheckbox;

    /// Space around the checkbox in the panel's accessory view, in points.
    const MARGIN: f64 = 12.0;

    pub async fn run(
        window: &slint::Window,
        request: SaveWithCheckbox<'_>,
    ) -> Option<(PathBuf, bool)> {
        let mtm = MainThreadMarker::new()?;
        let panel = NSSavePanel::savePanel(mtm);
        panel.setTitle(Some(&NSString::from_str(request.title)));
        panel.setNameFieldStringValue(&NSString::from_str(request.name));
        panel.setCanCreateDirectories(true);
        let types = NSArray::from_retained_slice(&[NSString::from_str(request.extension)]);
        // The replacement takes uniform type identifiers, which an
        // extension of Opal's own has none of until the app declares one.
        #[allow(deprecated)]
        panel.setAllowedFileTypes(Some(&types));
        if let Some(folder) = request.folder.and_then(NSURL::from_directory_path) {
            panel.setDirectoryURL(Some(&folder));
        }

        let checkbox = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &NSString::from_str(request.checkbox),
                None,
                None,
                mtm,
            )
        };
        checkbox.setState(if request.checked {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        checkbox.sizeToFit();
        let size = checkbox.frame().size;
        checkbox.setFrameOrigin(NSPoint::new(MARGIN, MARGIN));
        let accessory = NSView::initWithFrame(
            NSView::alloc(mtm),
            NSRect::new(
                NSPoint::new(0.0, 0.0),
                NSSize::new(size.width + 2.0 * MARGIN, size.height + 2.0 * MARGIN),
            ),
        );
        accessory.addSubview(&checkbox);
        panel.setAccessoryView(Some(&accessory));

        let (sender, receiver) = tokio::sync::oneshot::channel::<NSModalResponse>();
        let sender = Cell::new(Some(sender));
        let handler = RcBlock::new(move |response: NSModalResponse| {
            if let Some(sender) = sender.take() {
                let _ = sender.send(response);
            }
        });
        match parent(window) {
            Some(parent) => panel.beginSheetModalForWindow_completionHandler(&parent, &handler),
            None => panel.beginWithCompletionHandler(&handler),
        }
        let response = receiver.await.ok()?;
        if response != NSModalResponseOK {
            return None;
        }
        let path = panel.URL()?.to_file_path()?;
        Some((path, checkbox.state() == NSControlStateValueOn))
    }

    /// The `NSWindow` holding Slint's window, for the sheet.
    fn parent(window: &slint::Window) -> Option<Retained<NSWindow>> {
        let handle = window.window_handle();
        let handle = handle.window_handle().ok()?;
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return None;
        };
        let view = unsafe { Retained::retain(appkit.ns_view.as_ptr().cast::<NSView>()) }?;
        view.window()
    }
}

#[cfg(target_os = "windows")]
mod platform {
    // The common item dialog is a COM interface, which is unsafe to call.
    #![allow(unsafe_code)]

    use std::path::PathBuf;

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FileSaveDialog, IFileDialogCustomize,
        IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
    };
    use windows::core::{HRESULT, HSTRING, Interface, PCWSTR};

    use super::SaveWithCheckbox;

    /// The checkbox's id in the dialog.
    const CHECKBOX: u32 = 1;

    /// What `Show` returns when the dialog is cancelled
    /// (`HRESULT_FROM_WIN32(ERROR_CANCELLED)`).
    const CANCELLED: HRESULT = HRESULT(0x8007_04C7_u32.cast_signed());

    /// The request, owned, for the dialog's thread.
    struct Owned {
        title: String,
        kind: String,
        extension: String,
        name: String,
        folder: Option<PathBuf>,
        checkbox: String,
        checked: bool,
        /// The window the dialog belongs to, as a number (`HWND` can't
        /// cross threads).
        owner: Option<isize>,
    }

    pub async fn run(
        window: &slint::Window,
        request: SaveWithCheckbox<'_>,
    ) -> Option<(PathBuf, bool)> {
        let owned = Owned {
            title: request.title.to_owned(),
            kind: request.kind.to_owned(),
            extension: request.extension.to_owned(),
            name: request.name.to_owned(),
            folder: request.folder.map(PathBuf::from),
            checkbox: request.checkbox.to_owned(),
            checked: request.checked,
            owner: owner(window),
        };
        let (sender, receiver) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let _ = sender.send(show(&owned));
        });
        receiver.await.ok().flatten()
    }

    /// Slint's window, to own the dialog.
    fn owner(window: &slint::Window) -> Option<isize> {
        let handle = window.window_handle();
        let handle = handle.window_handle().ok()?;
        match handle.as_raw() {
            RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
            _ => None,
        }
    }

    fn show(request: &Owned) -> Option<(PathBuf, bool)> {
        // SAFETY: COM is started and stopped on this thread, around a
        // dialog whose objects are all dropped before it stops.
        unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
                return None;
            }
            let chosen = dialog(request);
            CoUninitialize();
            match chosen {
                Ok(chosen) => chosen,
                Err(error) => {
                    eprintln!("[opal-ui] the save dialog could not be shown: {error}");
                    None
                }
            }
        }
    }

    unsafe fn dialog(request: &Owned) -> windows::core::Result<Option<(PathBuf, bool)>> {
        unsafe {
            let dialog: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetTitle(&HSTRING::from(request.title.as_str()))?;
            let kind = HSTRING::from(request.kind.as_str());
            let pattern = HSTRING::from(format!("*.{}", request.extension));
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: PCWSTR(kind.as_ptr()),
                pszSpec: PCWSTR(pattern.as_ptr()),
            }])?;
            dialog.SetDefaultExtension(&HSTRING::from(request.extension.as_str()))?;
            dialog.SetFileName(&HSTRING::from(request.name.as_str()))?;
            if let Some(folder) = &request.folder {
                let item: windows::core::Result<IShellItem> =
                    SHCreateItemFromParsingName(&HSTRING::from(folder.as_os_str()), None);
                if let Ok(item) = item {
                    dialog.SetFolder(&item)?;
                }
            }
            let options = dialog.GetOptions()?;
            dialog.SetOptions(options | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM)?;
            let customize: IFileDialogCustomize = dialog.cast()?;
            customize.AddCheckButton(
                CHECKBOX,
                &HSTRING::from(request.checkbox.as_str()),
                request.checked,
            )?;

            let owner = request
                .owner
                .map(|hwnd| HWND(hwnd as *mut std::ffi::c_void));
            match dialog.Show(owner) {
                Ok(()) => {}
                Err(error) if error.code() == CANCELLED => return Ok(None),
                Err(error) => return Err(error),
            }
            let item = dialog.GetResult()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string();
            CoTaskMemFree(Some(name.0 as *const std::ffi::c_void));
            let ticked = customize.GetCheckButtonState(CHECKBOX)?.as_bool();
            Ok(path.ok().map(|path| (PathBuf::from(path), ticked)))
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use zbus::blocking::{Connection, MessageIterator};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    use super::SaveWithCheckbox;

    const DESTINATION: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const CHOOSER: &str = "org.freedesktop.portal.FileChooser";
    const REQUEST: &str = "org.freedesktop.portal.Request";
    /// The checkbox's id among the dialog's choices.
    const CHOICE: &str = "opal-checkbox";

    /// Numbers each request, for its handle token.
    static NEXT: AtomicU32 = AtomicU32::new(0);

    /// The request, owned, for the D-Bus thread.
    struct Owned {
        title: String,
        kind: String,
        extension: String,
        name: String,
        folder: Option<PathBuf>,
        checkbox: String,
        checked: bool,
        /// The window the dialog belongs to, as the portal names it
        /// (`x11:…`), or empty.
        parent: String,
    }

    pub async fn run(
        window: &slint::Window,
        request: SaveWithCheckbox<'_>,
    ) -> Option<(PathBuf, bool)> {
        let owned = Owned {
            title: request.title.to_owned(),
            kind: request.kind.to_owned(),
            extension: request.extension.to_owned(),
            name: request.name.to_owned(),
            folder: request.folder.map(PathBuf::from),
            checkbox: request.checkbox.to_owned(),
            checked: request.checked,
            parent: parent(window),
        };
        let (sender, receiver) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let chosen = show(&owned).unwrap_or_else(|error| {
                eprintln!("[opal-ui] the save dialog could not be shown: {error}");
                None
            });
            let _ = sender.send(chosen);
        });
        receiver.await.ok().flatten()
    }

    /// Slint's window, as the portal names it. Only X11 windows can be
    /// named without exporting a handle first; on Wayland the dialog is
    /// left unattached.
    fn parent(window: &slint::Window) -> String {
        let handle = window.window_handle();
        let Ok(handle) = handle.window_handle() else {
            return String::new();
        };
        match handle.as_raw() {
            RawWindowHandle::Xlib(xlib) => format!("x11:{:x}", xlib.window),
            RawWindowHandle::Xcb(xcb) => format!("x11:{:x}", xcb.window.get()),
            _ => String::new(),
        }
    }

    fn show(request: &Owned) -> zbus::Result<Option<(PathBuf, bool)>> {
        let connection = Connection::session()?;
        let token = format!(
            "opal{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let sender = connection
            .unique_name()
            .map_or_default(|name| name.trim_start_matches(':').replace('.', "_"));
        let expected = format!("{PATH}/request/{sender}/{token}");

        // Listen before asking, so the answer can't arrive first.
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(REQUEST)?
            .member("Response")?
            .build();
        let responses = MessageIterator::for_match_rule(rule, &connection, None)?;

        let pattern = format!("*.{}", request.extension);
        let filter = (request.kind.as_str(), vec![(0_u32, pattern.as_str())]);
        let no_options: Vec<(&str, &str)> = Vec::new();
        let choices = vec![(
            CHOICE,
            request.checkbox.as_str(),
            no_options,
            if request.checked { "true" } else { "false" },
        )];
        let mut options: HashMap<&str, Value<'_>> = HashMap::new();
        options.insert("handle_token", Value::from(token.as_str()));
        options.insert("modal", Value::from(true));
        options.insert("current_name", Value::from(request.name.as_str()));
        options.insert("filters", Value::from(vec![filter.clone()]));
        options.insert("current_filter", Value::from(filter));
        options.insert("choices", Value::from(choices));
        if let Some(folder) = &request.folder {
            use std::os::unix::ffi::OsStrExt;
            let mut bytes = folder.as_os_str().as_bytes().to_vec();
            bytes.push(0);
            options.insert("current_folder", Value::from(bytes));
        }

        let reply = connection.call_method(
            Some(DESTINATION),
            PATH,
            Some(CHOOSER),
            "SaveFile",
            &(request.parent.as_str(), request.title.as_str(), options),
        )?;
        let handle: OwnedObjectPath = reply.body().deserialize()?;

        for message in responses {
            let message = message?;
            let path = message.header().path().map(ToString::to_string);
            if path.as_deref() != Some(handle.as_str()) && path.as_deref() != Some(&expected) {
                continue;
            }
            let (response, results): (u32, HashMap<String, OwnedValue>) =
                message.body().deserialize()?;
            if response != 0 {
                return Ok(None);
            }
            return Ok(chosen(&results, request.checked));
        }
        Ok(None)
    }

    /// The chosen file and the checkbox, from the portal's answer.
    fn chosen(results: &HashMap<String, OwnedValue>, checked: bool) -> Option<(PathBuf, bool)> {
        let uris: Vec<String> = results.get("uris")?.try_clone().ok()?.try_into().ok()?;
        let path = uris.first().and_then(|uri| file_path(uri))?;
        let choices: Vec<(String, String)> = results
            .get("choices")
            .and_then(|value| value.try_clone().ok())
            .and_then(|value| value.try_into().ok())
            .unwrap_or_default();
        let ticked = choices
            .iter()
            .find(|(id, _)| id == CHOICE)
            .map_or(checked, |(_, value)| value == "true");
        Some((path, ticked))
    }

    /// The path in a `file://` address, with `%xx` escapes decoded.
    fn file_path(uri: &str) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        let encoded = uri.strip_prefix("file://")?.as_bytes();
        let mut bytes = Vec::with_capacity(encoded.len());
        let mut i = 0;
        while i < encoded.len() {
            let byte = encoded[i];
            let escaped = (byte == b'%')
                .then(|| encoded.get(i + 1..i + 3))
                .flatten()
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok());
            if let Some(decoded) = escaped {
                bytes.push(decoded);
                i += 3;
            } else {
                bytes.push(byte);
                i += 1;
            }
        }
        Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
    }

    #[cfg(test)]
    mod tests {
        use super::file_path;
        use std::path::PathBuf;

        #[test]
        fn file_addresses_are_decoded() {
            assert_eq!(
                file_path("file:///home/a/Sunday%20morning.opal-service"),
                Some(PathBuf::from("/home/a/Sunday morning.opal-service"))
            );
            assert_eq!(file_path("https://example.org/a"), None);
        }
    }
}
