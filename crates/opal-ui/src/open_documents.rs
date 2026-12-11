//! Opal files to open that arrive from outside while Opal runs: from the
//! command line of a second launch (handed over by the app), and on macOS
//! from the Finder, which sends the running app an "open documents" Apple
//! event rather than starting it again.
//!
//! Each arrives on an [`Inbox`]; [`Inbox::deliver`] hands them to the
//! operator window on the event loop.
//!
//! winit 0.30 (under Slint) doesn't pass on `application:openURLs:`, so on
//! macOS Opal answers the Apple event itself. `AppKit` installs its own
//! handler while it finishes launching, so Opal's is installed just after,
//! when `NSApplicationWillFinishLaunchingNotification` is posted: early
//! enough for the files a double-click starts Opal with.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Files waiting to be opened.
#[derive(Debug, Clone, Default)]
pub struct Inbox(Arc<Mutex<Vec<PathBuf>>>);

impl Inbox {
    /// Adds files to open.
    pub fn push(&self, files: impl IntoIterator<Item = PathBuf>) {
        if let Ok(mut waiting) = self.0.lock() {
            waiting.extend(files);
        }
    }

    /// Takes the files waiting.
    #[must_use]
    pub fn take(&self) -> Vec<PathBuf> {
        self.0
            .lock()
            .map_or_default(|mut waiting| std::mem::take(&mut *waiting))
    }

    /// Opens what arrives with `open`, on the event loop, until the timer
    /// returned is dropped.
    #[must_use]
    pub fn deliver(&self, open: impl Fn(PathBuf) + 'static) -> slint::Timer {
        let inbox = self.clone();
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(250),
            move || {
                for file in inbox.take() {
                    opal_crash::guard(|| open(file.clone()));
                }
            },
        );
        timer
    }

    /// On macOS, answers the Finder's "open documents" Apple events by
    /// adding their files here. Call before the event loop starts.
    pub fn listen_for_apple_events(&self) {
        #[cfg(target_os = "macos")]
        macos::listen(self.clone());
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "AppKit and Apple events through objc2")]
mod macos {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_foundation::NSString;

    use super::Inbox;

    /// `kCoreEventClass` and `kAEOpenDocuments`, 'aevt' and 'odoc'.
    const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
    const OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
    /// `keyDirectObject` ('----') and `typeFileURL` ('furl').
    const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
    const FILE_URL: u32 = u32::from_be_bytes(*b"furl");

    thread_local! {
        static INBOX: RefCell<Option<(Inbox, Retained<Handler>)>> = const { RefCell::new(None) };
    }

    define_class!(
        // Receives the launch notification, then the Apple events.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "OpalOpenDocuments"]
        struct Handler;

        impl Handler {
            #[unsafe(method(willFinishLaunching:))]
            fn will_finish_launching(&self, _notification: &AnyObject) {
                install(self);
            }

            #[unsafe(method(openDocuments:withReply:))]
            fn open_documents(&self, event: &AnyObject, _reply: &AnyObject) {
                let files = files_in(event);
                INBOX.with(|inbox| {
                    if let Some((inbox, _)) = inbox.borrow().as_ref() {
                        inbox.push(files);
                    }
                });
            }
        }
    );

    /// Opal's handler for "open documents", in place of `AppKit`'s.
    fn install(handler: &Handler) {
        unsafe {
            let manager: *mut AnyObject =
                msg_send![objc2::class!(NSAppleEventManager), sharedAppleEventManager];
            if let Some(manager) = manager.as_ref() {
                let _: () = msg_send![
                    manager,
                    setEventHandler: handler,
                    andSelector: sel!(openDocuments:withReply:),
                    forEventClass: CORE_EVENT_CLASS,
                    andEventID: OPEN_DOCUMENTS
                ];
            }
        }
    }

    /// The files an "open documents" event names.
    fn files_in(event: &AnyObject) -> Vec<PathBuf> {
        let mut files = Vec::new();
        unsafe {
            let list: *mut AnyObject = msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT];
            let Some(list) = list.as_ref() else {
                return files;
            };
            let count: isize = msg_send![list, numberOfItems];
            // Apple event lists count from 1.
            for index in 1..=count {
                let item: *mut AnyObject = msg_send![list, descriptorAtIndex: index];
                let Some(item) = item.as_ref() else { continue };
                let url: *mut AnyObject = msg_send![item, coerceToDescriptorType: FILE_URL];
                let Some(url) = url.as_ref() else { continue };
                let text: *mut NSString = msg_send![url, stringValue];
                let Some(text) = text.as_ref() else { continue };
                let parsed: *mut AnyObject = msg_send![objc2::class!(NSURL), URLWithString: text];
                let Some(parsed) = parsed.as_ref() else {
                    continue;
                };
                let path: *mut NSString = msg_send![parsed, path];
                if let Some(path) = path.as_ref() {
                    files.push(PathBuf::from(path.to_string()));
                }
            }
        }
        files
    }

    pub fn listen(inbox: Inbox) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let handler: Retained<Handler> = unsafe { msg_send![Handler::alloc(mtm), init] };
        unsafe {
            let centre: *mut AnyObject =
                msg_send![objc2::class!(NSNotificationCenter), defaultCenter];
            if let Some(centre) = centre.as_ref() {
                let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
                let none: *const AnyObject = std::ptr::null();
                let _: () = msg_send![
                    centre,
                    addObserver: &*handler,
                    selector: sel!(willFinishLaunching:),
                    name: &*name,
                    object: none
                ];
            }
        }
        // Slint may have finished launching already (a window shown
        // before the event loop): then the handler goes in now.
        install(&handler);
        INBOX.with(|state| *state.borrow_mut() = Some((inbox, handler)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_wait_until_taken() {
        let inbox = Inbox::default();
        inbox.push([PathBuf::from("/a/Sunday.opal-service")]);
        inbox.push([PathBuf::from("/b/Hymns.opal-pack")]);
        assert_eq!(inbox.take().len(), 2);
        assert_eq!(inbox.take(), Vec::<PathBuf>::new());
    }
}
