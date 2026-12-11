//! macOS: Opal's own entries in the application menu.
//!
//! Check for updates… sits under About, and Shortcuts… and Remote access…
//! under Settings…, in the application menu, the bold menu named after the app. Slint's menu bar only moves
//! entries with a standard role (About, Settings…, Quit) into that menu, so
//! these are added to it here as native items. Each one runs the same
//! `MainMenu` entry id as on Windows and Linux, so nothing bypasses the
//! command bus.
//!
//! Windows don't offer tabs either: `AppKit` would otherwise add Show Tab Bar
//! and Show All Tabs to the View menu, which mean nothing in Opal.
//!
//! Slint makes the application menu again when the menu bar is rebuilt
//! (another window's menu, a change of language), which drops these items;
//! a timer puts them back.

// Creating AppKit objects and sending them messages is unsafe in objc2;
// everything here runs on the main thread, where AppKit may be used.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem, NSWindow};
use objc2_foundation::NSString;

/// The first tag Opal's items use, so they can be found again.
const FIRST_TAG: isize = 0x0_7A1_000;

/// An item added to the application menu: it runs `MainMenu` entry `id`.
pub struct Entry {
    pub id: &'static str,
    pub title: String,
    /// Straight after About (Check for updates…), not after Settings….
    pub after_about: bool,
}

struct State {
    /// The entries to add, after `after` (the Settings… item's title).
    entries: Vec<Entry>,
    after: String,
    target: Retained<Target>,
    chosen: Box<dyn Fn(&'static str)>,
    // Puts the items back when the menu is made again.
    _timer: slint::Timer,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

define_class!(
    // The target of every item Opal adds: it passes the item's tag on.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OpalAppMenuTarget"]
    struct Target;

    impl Target {
        #[unsafe(method(chosen:))]
        fn chosen(&self, sender: &NSMenuItem) {
            chosen(sender.tag());
        }
    }
);

/// Runs the item with `tag`, once the menu has closed.
fn chosen(tag: isize) {
    let id = STATE.with(|state| {
        let state = state.borrow();
        let state = state.as_ref()?;
        let index = usize::try_from(tag - FIRST_TAG).ok()?;
        state.entries.get(index).map(|entry| entry.id)
    });
    if let Some(id) = id {
        // Slint is not re-entered from inside AppKit's menu tracking.
        slint::Timer::single_shot(Duration::ZERO, move || {
            opal_crash::guard(|| {
                STATE.with(|state| {
                    if let Some(state) = state.borrow().as_ref() {
                        (state.chosen)(id);
                    }
                });
            });
        });
    }
}

/// Adds `entries` to the application menu after the item titled `after`
/// (Settings…), now and whenever the menu is made again. `chosen` runs an
/// item. Also turns window tabs off, so the View menu has no tab entries.
pub fn install(entries: Vec<Entry>, after: String, chosen: impl Fn(&'static str) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);
    let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(400),
        ensure,
    );
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            entries,
            after,
            target,
            chosen: Box::new(chosen),
            _timer: timer,
        });
    });
    ensure();
}

/// The application menu, the first in the menu bar.
fn app_menu(mtm: MainThreadMarker) -> Option<Retained<NSMenu>> {
    let main = NSApplication::sharedApplication(mtm).mainMenu()?;
    if main.numberOfItems() == 0 {
        return None;
    }
    main.itemAtIndex(0)?.submenu()
}

/// Adds Opal's items to the application menu if they aren't there.
fn ensure() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(menu) = app_menu(mtm) else {
        return;
    };
    if menu.itemWithTag(FIRST_TAG).is_some() {
        return;
    }
    STATE.with(|state| {
        let state = state.borrow();
        let Some(state) = state.as_ref() else {
            return;
        };
        let item_for = |index: usize, entry: &Entry| {
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(&entry.title),
                    Some(sel!(chosen:)),
                    &NSString::new(),
                )
            };
            unsafe { item.setTarget(Some(&state.target)) };
            item.setTag(FIRST_TAG + isize::try_from(index).unwrap_or(0));
            item
        };
        // After About (the first item), in order.
        let mut at = 1.min(menu.numberOfItems());
        for (index, entry) in state.entries.iter().enumerate() {
            if entry.after_about {
                menu.insertItem_atIndex(&item_for(index, entry), at);
                at += 1;
            }
        }
        // The rest straight after Settings…, or after those if there is
        // no Settings….
        let after = NSString::from_str(&state.after);
        let settings = menu.indexOfItemWithTitle(&after);
        let mut at = if settings >= 0 { settings + 1 } else { at };
        for (index, entry) in state.entries.iter().enumerate() {
            if !entry.after_about {
                menu.insertItem_atIndex(&item_for(index, entry), at);
                at += 1;
            }
        }
    });
}
