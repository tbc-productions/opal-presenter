//! Saving the panel layout per screen arrangement.
//!
//! The core owns the layout and does no IO, so saving is a subscriber's job:
//! [`SavedLayouts`] is told about every `layout_changed` event and writes the
//! layout file a moment after the last change. When the screens change it
//! picks the layout saved for the new arrangement, which the caller restores
//! with `layout.restore`, so the change goes through the command bus like
//! any other.

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Duration;

use opal_docking::store::{LayoutStore, ScreenArrangement, StoreError};
use opal_docking::{Layout, panels};

/// How long to wait after the last change before saving.
const SAVE_DELAY: Duration = Duration::from_millis(600);

type FailureSink = Box<dyn Fn(Option<String>)>;

/// Keeps the layout file in step with the core's layout.
pub struct SavedLayouts {
    store: Option<LayoutStore>,
    /// `None` until the screens are known.
    screens: Option<ScreenArrangement>,
    current: Layout,
    timer: slint::Timer,
    failed: bool,
    on_failure: FailureSink,
    this: Weak<RefCell<SavedLayouts>>,
}

impl SavedLayouts {
    /// Opens the layout file at its usual place (or under
    /// `OPAL_CONFIG_DIR`). Returns `None` if there is no configuration
    /// directory. Problems reading the file are reported and the file is
    /// treated as empty.
    #[must_use]
    pub fn open_default_store() -> Option<LayoutStore> {
        LayoutStore::default_path().map(|path| {
            let (store, error) = LayoutStore::open(path);
            if let Some(error) = error {
                eprintln!("{}: {error}", store.path().display());
            }
            store
        })
    }

    /// The layout to start the core with: the one saved most recently, or
    /// the default. The screens are not known before the window is shown;
    /// [`Self::set_screens`] corrects this once they are.
    #[must_use]
    pub fn starting_layout(store: Option<&LayoutStore>) -> Layout {
        let default = panels::default_layout();
        store.map_or_else(
            || default.clone(),
            |store| {
                store.layout_for(
                    &ScreenArrangement::default(),
                    &panels::operator_panels(),
                    &default,
                )
            },
        )
    }

    /// Starts saving. `current` is the layout the core started with.
    /// `on_failure` is told when saving fails (with the reason) and when it
    /// works again (`None`). With no `store`, nothing is saved.
    #[must_use]
    pub fn new(
        store: Option<LayoutStore>,
        current: Layout,
        on_failure: impl Fn(Option<String>) + 'static,
    ) -> Rc<RefCell<Self>> {
        Rc::new_cyclic(|this| {
            RefCell::new(Self {
                store,
                screens: None,
                current,
                timer: slint::Timer::default(),
                failed: false,
                on_failure: Box::new(on_failure),
                this: this.clone(),
            })
        })
    }

    /// Whether the screens are known yet.
    #[must_use]
    pub fn screens_known(&self) -> bool {
        self.screens.is_some()
    }

    /// The core announced a new layout.
    pub fn changed(&mut self, layout: Layout) {
        if layout != self.current {
            self.current = layout;
            self.schedule_save();
        }
    }

    /// The screens are now `screens`. Returns the layout saved for them, if
    /// it should replace the current one; restore it with `layout.restore`.
    ///
    /// When the screens first become known, the current layout stays unless
    /// one was saved for exactly those screens. When they change, the
    /// current layout is remembered for the old arrangement first.
    pub fn set_screens(&mut self, screens: Option<ScreenArrangement>) -> Option<Layout> {
        let screens = screens?;
        if self.screens.as_ref().map(ScreenArrangement::key) == Some(screens.key()) {
            return None;
        }
        let known = panels::operator_panels();
        let default = panels::default_layout();
        let restore = self.store.as_mut().and_then(|store| match &self.screens {
            None => store
                .file()
                .layouts
                .contains_key(&screens.key())
                .then(|| store.layout_for(&screens, &known, &default)),
            Some(old) => {
                store.remember(old, &self.current);
                Some(store.layout_for(&screens, &known, &default))
            }
        });
        self.screens = Some(screens);
        self.schedule_save();
        restore.filter(|layout| *layout != self.current)
    }

    /// Saves now. Call before quitting. Does nothing until the screens are
    /// known, since the layout would be saved under the wrong arrangement.
    pub fn save_now(&mut self) {
        self.timer.stop();
        let (Some(store), Some(screens)) = (&mut self.store, &self.screens) else {
            return;
        };
        store.remember(screens, &self.current);
        match store.save() {
            Ok(()) => {
                if self.failed {
                    self.failed = false;
                    (self.on_failure)(None);
                }
            }
            Err(error) => {
                self.failed = true;
                (self.on_failure)(Some(describe(&error)));
            }
        }
    }

    fn schedule_save(&self) {
        if self.store.is_none() {
            return;
        }
        let this = self.this.clone();
        self.timer
            .start(slint::TimerMode::SingleShot, SAVE_DELAY, move || {
                opal_crash::guard(|| {
                    if let Some(saved) = this.upgrade() {
                        saved.borrow_mut().save_now();
                    }
                });
            });
    }
}

fn describe(error: &StoreError) -> String {
    error.to_string()
}
