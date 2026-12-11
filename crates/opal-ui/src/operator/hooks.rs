//! What the app does for the window that the interface can't do itself:
//! starting and stopping the MCP server when remote control is turned on
//! or off (`settings.set_remote_control`), and keeping the pointer off
//! the output screens (`output.set_keep_pointer_off`).

use slint::ComponentHandle;

use super::Operator;
use crate::{AccessModel, MainMenu};

/// Starts the MCP server (`true`), returning where it listens, or stops
/// it (`false`).
pub type RemoteControl = Box<dyn Fn(bool) -> Option<String>>;

/// Keeps the pointer off the output screens, or stops.
pub type KeepPointerOff = Box<dyn Fn(bool)>;

#[derive(Default)]
pub(super) struct Hooks {
    remote: Option<RemoteControl>,
    pointer: Option<KeepPointerOff>,
}

impl Operator {
    /// How to start and stop the MCP server, and whether remote control
    /// is on now (the server already started if so).
    pub fn set_remote_control(&self, hook: RemoteControl, address: Option<String>, on: bool) {
        self.hooks.borrow_mut().remote = Some(hook);
        self.window.global::<AccessModel<'_>>().set_enabled(on);
        if on {
            self.set_mcp_address(address);
        } else {
            self.hide_mcp_address();
        }
    }

    /// How to keep the pointer off the output screens. Without it (on
    /// Wayland) View › Keep pointer off output screens is hidden.
    pub fn set_keep_pointer_off(&self, hook: KeepPointerOff) {
        self.hooks.borrow_mut().pointer = Some(hook);
        self.window
            .global::<MainMenu<'_>>()
            .set_can_keep_pointer_off(true);
    }

    /// Remote control was turned on or off.
    pub(super) fn remote_control_changed(&self, on: bool) {
        self.window.global::<AccessModel<'_>>().set_enabled(on);
        self.show_integrations();
        let address = self.hooks.borrow().remote.as_ref().map(|start| start(on));
        match (on, address) {
            (true, Some(address)) => self.set_mcp_address(address),
            _ => self.hide_mcp_address(),
        }
    }

    /// Shows whether the pointer is kept off the output screens, and keeps
    /// it so.
    pub(super) fn show_keep_pointer_off(&self, on: bool) {
        self.window
            .global::<MainMenu<'_>>()
            .set_pointer_kept_off(on);
        if let Some(set) = &self.hooks.borrow().pointer {
            set(on);
        }
    }
}
