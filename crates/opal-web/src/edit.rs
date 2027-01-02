//! Undo, redo, cut, copy, paste and select all in a web page (macOS).
//!
//! A web view inside a window hands every key pressed with Command to the
//! menu bar, whose Edit menu acts on Opal's own text fields and library.
//! While a page has the keyboard these go to the page instead, whether by
//! their keys ([`EditKeys`]) or from the menu ([`edit_page`]). On Windows
//! the page has a window of its own and takes the keys itself.

/// What an Edit menu entry or its keys do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    /// Takes back the last typing.
    Undo,
    /// Does it again.
    Redo,
    /// Cuts the selection.
    Cut,
    /// Copies the selection.
    Copy,
    /// Pastes the clipboard.
    Paste,
    /// Selects everything.
    SelectAll,
}

impl Edit {
    /// What Command (and Shift) with the key that types `typed` does.
    #[cfg_attr(
        not(target_os = "macos"),
        allow(dead_code, reason = "pages take their own keys elsewhere")
    )]
    fn of_key(typed: &str, shift: bool) -> Option<Self> {
        Some(match (typed.to_lowercase().as_str(), shift) {
            ("z", false) => Self::Undo,
            ("z", true) => Self::Redo,
            ("x", false) => Self::Cut,
            ("c", false) => Self::Copy,
            ("v", false) => Self::Paste,
            ("a", false) => Self::SelectAll,
            _ => return None,
        })
    }
}

/// Does `edit` in the web page that has the keyboard. Returns false, doing
/// nothing, when none has.
#[must_use]
pub fn edit_page(edit: Edit) -> bool {
    #[cfg(target_os = "macos")]
    {
        keys::edit_page(edit)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = edit;
        false
    }
}

#[cfg(target_os = "macos")]
pub(crate) use keys::EditKeys;

#[cfg(target_os = "macos")]
mod keys {
    #![allow(unsafe_code, reason = "AppKit's event monitor and actions")]

    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, sel};
    use objc2_app_kit::{
        NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSView, NSWindow,
    };
    use objc2_web_kit::WKWebView;

    use super::Edit;

    /// Sends the editing keys to the page with the keyboard, for as long
    /// as it is kept.
    pub(crate) struct EditKeys(Option<Retained<AnyObject>>);

    impl EditKeys {
        pub(crate) fn watch() -> Self {
            let handler = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
                // SAFETY: AppKit gives the monitor a live event.
                if take(unsafe { event.as_ref() }) {
                    std::ptr::null_mut()
                } else {
                    event.as_ptr()
                }
            });
            // SAFETY: the block returns the event it was given, or null.
            Self(unsafe {
                NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                    NSEventMask::KeyDown,
                    &handler,
                )
            })
        }
    }

    impl Drop for EditKeys {
        fn drop(&mut self) {
            if let Some(monitor) = self.0.take() {
                // SAFETY: it is the monitor AppKit made.
                unsafe { NSEvent::removeMonitor(&monitor) };
            }
        }
    }

    /// Does what the key pressed does in a page, if a page has the
    /// keyboard. Returns whether the key has been dealt with.
    fn take(event: &NSEvent) -> bool {
        let Some(main) = MainThreadMarker::new() else {
            return false;
        };
        let held = event.modifierFlags()
            & (NSEventModifierFlags::Command
                | NSEventModifierFlags::Shift
                | NSEventModifierFlags::Option
                | NSEventModifierFlags::Control);
        let shift = held.contains(NSEventModifierFlags::Shift);
        if held - NSEventModifierFlags::Shift != NSEventModifierFlags::Command {
            return false;
        }
        let edit = event
            .characters()
            .and_then(|typed| Edit::of_key(&typed.to_string(), shift));
        match (edit, event.window(main)) {
            (Some(edit), Some(window)) if page_has_keyboard(&window) => {
                send(edit, &window);
                true
            }
            _ => false,
        }
    }

    pub(super) fn edit_page(edit: Edit) -> bool {
        let Some(main) = MainThreadMarker::new() else {
            return false;
        };
        let window = NSApplication::sharedApplication(main)
            .keyWindow()
            .filter(|window| page_has_keyboard(window));
        if let Some(window) = &window {
            send(edit, window);
        }
        window.is_some()
    }

    /// Whether what has the keyboard in `window` is a web view, or a view
    /// inside one.
    fn page_has_keyboard(window: &NSWindow) -> bool {
        let mut view = window
            .firstResponder()
            .and_then(|responder| responder.downcast::<NSView>().ok());
        while let Some(each) = view {
            if each.downcast_ref::<WKWebView>().is_some() {
                return true;
            }
            // SAFETY: read on the main thread, and kept while used.
            view = unsafe { each.superview() };
        }
        false
    }

    /// Sends the system's own editing action to what has the keyboard in
    /// `window`, and on to what holds it until something takes it.
    fn send(edit: Edit, window: &NSWindow) {
        let action = match edit {
            Edit::Undo => sel!(undo:),
            Edit::Redo => sel!(redo:),
            Edit::Cut => sel!(cut:),
            Edit::Copy => sel!(copy:),
            Edit::Paste => sel!(paste:),
            Edit::SelectAll => sel!(selectAll:),
        };
        if let Some(responder) = window.firstResponder() {
            // SAFETY: standard actions, which may be given no sender.
            unsafe { responder.tryToPerform_with(action, None) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Edit;

    #[test]
    fn the_editing_keys_are_known_and_no_others() {
        assert_eq!(Edit::of_key("v", false), Some(Edit::Paste));
        assert_eq!(Edit::of_key("V", false), Some(Edit::Paste), "caps lock");
        assert_eq!(Edit::of_key("z", false), Some(Edit::Undo));
        assert_eq!(Edit::of_key("Z", true), Some(Edit::Redo));
        assert_eq!(Edit::of_key("v", true), None);
        assert_eq!(Edit::of_key("k", false), None);
    }
}
