//! List keys: the keys that move through the Service panel's list while it
//! has the keyboard.
//!
//! They are not commands. Moving the selection belongs to the list, and
//! what a list key changes runs a command for the entries chosen
//! (`service.move`, `service.remove`, `live.go_to_entry` …). They have ids
//! and default keys like commands, so Settings › Shortcuts lists them and
//! `settings.set_shortcuts` changes them. A list key wins over a command
//! with the same key only while the list has the keyboard.
//!
//! Select all is not among them: it is always the system's key (⌘A on
//! macOS, Ctrl+A elsewhere), so it cannot be changed.

use crate::Shortcut;

/// One list key: an id (`list.next`), its Fluent title and default keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListKey {
    /// Its stable id, such as `list.next`.
    pub id: &'static str,
    /// The Fluent message for its title.
    pub fluent: &'static str,
    /// Its default keys, first the main one.
    pub shortcuts: &'static [Shortcut],
}

impl ListKey {
    const fn new(id: &'static str, fluent: &'static str, shortcuts: &'static [Shortcut]) -> Self {
        Self {
            id,
            fluent,
            shortcuts,
        }
    }
}

/// Every list key, in the order Settings › Shortcuts shows them.
pub const LIST_KEYS: &[ListKey] = &[
    ListKey::new("list.previous", "list-key-previous", &[Shortcut::new("Up")]),
    ListKey::new("list.next", "list-key-next", &[Shortcut::new("Down")]),
    ListKey::new(
        "list.extend_previous",
        "list-key-extend-previous",
        &[Shortcut::new("Shift+Up")],
    ),
    ListKey::new(
        "list.extend_next",
        "list-key-extend-next",
        &[Shortcut::new("Shift+Down")],
    ),
    ListKey::new("list.first", "list-key-first", &[Shortcut::new("Home")]),
    ListKey::new("list.last", "list-key-last", &[Shortcut::new("End")]),
    ListKey::new("list.expand", "list-key-expand", &[Shortcut::new("Right")]),
    ListKey::new(
        "list.collapse",
        "list-key-collapse",
        &[Shortcut::new("Left")],
    ),
    ListKey::new(
        "list.preview",
        "list-key-preview",
        &[Shortcut::new("Space")],
    ),
    ListKey::new("list.show", "list-key-show", &[Shortcut::new("Enter")]),
    ListKey::new("list.rename", "list-key-rename", &[Shortcut::new("F2")]),
    ListKey::new(
        "list.properties",
        "list-key-properties",
        &[Shortcut::new("Alt+Enter")],
    ),
    ListKey::new(
        "list.remove",
        "list-key-remove",
        &[Shortcut::new("Delete"), Shortcut::new("Backspace")],
    ),
    ListKey::new(
        "list.move_up",
        "list-key-move-up",
        &[Shortcut::new("Mod+Up")],
    ),
    ListKey::new(
        "list.move_down",
        "list-key-move-down",
        &[Shortcut::new("Mod+Down")],
    ),
    ListKey::new(
        "list.move_to_top",
        "list-key-move-to-top",
        &[Shortcut::new("Mod+Home")],
    ),
    ListKey::new(
        "list.move_to_bottom",
        "list-key-move-to-bottom",
        &[Shortcut::new("Mod+End")],
    ),
    ListKey::new("list.leave", "list-key-leave", &[Shortcut::new("Escape")]),
];

/// The list key with this id.
#[must_use]
pub fn list_key(id: &str) -> Option<&'static ListKey> {
    LIST_KEYS.iter().find(|key| key.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_keys_are_well_formed_and_their_own() {
        let mut ids = std::collections::BTreeSet::new();
        for key in LIST_KEYS {
            assert!(key.id.starts_with("list."), "{}", key.id);
            assert!(ids.insert(key.id), "{} twice", key.id);
            assert!(
                crate::registry().get(key.id).is_none(),
                "{} is a command too",
                key.id
            );
            assert_eq!(
                key.fluent,
                format!("list-key-{}", key.id["list.".len()..].replace('_', "-"))
            );
            for shortcut in key.shortcuts {
                assert_eq!(shortcut.validate(), Ok(()), "{}", key.id);
            }
        }
        // Each key does one thing in a list.
        let mut keys = std::collections::BTreeSet::new();
        for shortcut in LIST_KEYS.iter().flat_map(|key| key.shortcuts) {
            assert!(keys.insert(shortcut.as_str()), "{shortcut} twice");
        }
    }
}
