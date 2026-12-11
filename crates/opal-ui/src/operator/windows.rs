//! The Window menu's list of Opal's open windows: the main window, the
//! editor while it is open, and each audience and stage screen showing in
//! a window of its own. The one in front is ticked, and choosing one
//! brings it to the front. These act on the windows directly, as their
//! title bars do; they are not commands (see `docs/design/classic-layout.md`).

use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::Operator;
use crate::{MainMenu, WindowEntry, wgpu_bridge};

/// How often the list is brought up to date, so the tick follows the
/// window in front.
const REFRESH: Duration = Duration::from_millis(300);

/// One output window, as the app that runs the outputs reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputWindow {
    /// The core's name for the output, such as `main`.
    pub output: opal_api::OutputId,
    /// What [`OutputWindows::bring_to_front`] takes to find the window.
    pub key: u32,
    /// Whether it has the keyboard.
    pub front: bool,
}

/// The output windows, from the app that runs them.
pub struct OutputWindows {
    /// The output windows on screen now.
    pub list: Box<dyn Fn() -> Vec<OutputWindow>>,
    /// Brings the window with this key to the front.
    pub bring_to_front: Box<dyn Fn(u32)>,
}

/// A window the list can bring forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Main,
    Editor,
    Output(u32),
}

/// The Window menu's list and what each entry brings forward.
#[derive(Default)]
pub(super) struct WindowList {
    outputs: Option<OutputWindows>,
    shown: Vec<(Target, SharedString, bool)>,
    timer: slint::Timer,
}

impl Operator {
    /// Tells the Window menu how to find the output windows and bring one
    /// forward.
    pub fn set_output_windows(&self, outputs: OutputWindows) {
        self.windows.borrow_mut().outputs = Some(outputs);
        self.refresh_window_list(true);
    }

    /// Starts keeping the Window menu's list up to date.
    pub(super) fn connect_window_list(&self) {
        let weak = self.this.clone();
        self.window
            .global::<MainMenu<'_>>()
            .on_window_chosen(move |index| {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.window_chosen(index);
                    }
                });
            });
        let weak = self.this.clone();
        self.windows
            .borrow()
            .timer
            .start(slint::TimerMode::Repeated, REFRESH, move || {
                opal_crash::guard(|| {
                    if let Some(operator) = weak.upgrade() {
                        operator.refresh_window_list(false);
                    }
                });
            });
        self.refresh_window_list(true);
    }

    /// Lists the open windows in the Window menu, if anything changed (or
    /// always, with `force`).
    fn refresh_window_list(&self, force: bool) {
        let text = &self.text;
        let mut shown = vec![(
            Target::Main,
            SharedString::from(text.text("app-name")),
            wgpu_bridge::has_focus(self.window.window()),
        )];
        if self.editor.borrow().window_shown {
            shown.push((
                Target::Editor,
                self.editor_model().get_window_title(),
                wgpu_bridge::has_focus(self.editor_window.window()),
            ));
        }
        let outputs = self
            .windows
            .borrow()
            .outputs
            .as_ref()
            .map_or_else(Vec::new, |outputs| (outputs.list)());
        let named = self.output_window_names(&outputs);
        for (window, name) in outputs.iter().zip(named) {
            shown.push((Target::Output(window.key), name.into(), window.front));
        }
        let mut list = self.windows.borrow_mut();
        if !force && list.shown == shown {
            return;
        }
        let entries: Vec<WindowEntry> = shown
            .iter()
            .map(|(_, title, front)| WindowEntry {
                title: title.clone(),
                front: *front,
            })
            .collect();
        list.shown = shown;
        drop(list);
        self.window
            .global::<MainMenu<'_>>()
            .set_windows(ModelRc::new(VecModel::from(entries)));
    }

    /// The names the Window menu gives output windows: the audience screen
    /// for the main output, and each other screen by its number.
    fn output_window_names(&self, outputs: &[OutputWindow]) -> Vec<String> {
        let view = self.view.borrow();
        let monitors = view.outputs.as_ref();
        outputs
            .iter()
            .map(|window| {
                if window.output.0 == opal_api::OutputId::MAIN {
                    return self.text.text("output-name-main");
                }
                let number = monitors
                    .and_then(|list| list.outputs.iter().find(|info| info.id == window.output))
                    .and_then(|info| info.monitor)
                    .map_or_else(|| window.output.0.clone(), |index| (index + 1).to_string());
                self.text
                    .text_with("menu-screen-window", &[("number", &number)])
            })
            .collect()
    }

    /// Brings the window at `index` in the list to the front.
    fn window_chosen(&self, index: i32) {
        let target = usize::try_from(index)
            .ok()
            .and_then(|index| self.windows.borrow().shown.get(index).map(|(t, ..)| *t));
        match target {
            Some(Target::Main) => wgpu_bridge::raise(self.window.window()),
            Some(Target::Editor) => self.show_editor_window(),
            Some(Target::Output(key)) => {
                if let Some(outputs) = self.windows.borrow().outputs.as_ref() {
                    (outputs.bring_to_front)(key);
                }
            }
            None => {}
        }
        // A checkable entry ticks itself when chosen; show the truth.
        self.refresh_window_list(true);
    }
}
