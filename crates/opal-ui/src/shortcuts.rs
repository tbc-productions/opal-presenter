//! Keyboard shortcuts. The defaults come from the command bus registry
//! (each command's `shortcuts`), not from the Slint files: a key press is
//! turned into the registry's notation (`Mod+Shift+Z`) and looked up.
//!
//! Two shortcuts are not commands. [`PALETTE`] opens the command palette:
//! the palette is how commands are reached, so it belongs to the interface
//! rather than the command bus. [`SELECT_ALL`] chooses every row of the list
//! that has the keyboard; it is the system's own key, so it cannot be changed.

use std::collections::HashMap;

use opal_api::{Descriptor, LIST_KEYS, ListKey, Shortcut, registry};
use opal_i18n::Localiser;
use slint::platform::Key;

/// Opens the command palette.
pub const PALETTE: Shortcut = Shortcut::new("Mod+K");

/// Chooses every row of the list that has the keyboard: ⌘A on macOS,
/// Ctrl+A elsewhere, as in every app. Text boxes keep it for their text.
pub const SELECT_ALL: Shortcut = Shortcut::new("Mod+A");

/// A key press as Slint reports it.
#[allow(
    clippy::struct_excessive_bools,
    reason = "one per modifier key, as Slint reports them"
)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyPress {
    /// The key's text: a character, or one of Slint's special key codes.
    pub text: String,
    /// Slint's `control`: Command on macOS, Ctrl elsewhere.
    pub control: bool,
    /// Alt (Option on macOS).
    pub alt: bool,
    /// Shift.
    pub shift: bool,
    /// Slint's `meta`: Control on macOS, the Windows or Super key elsewhere.
    pub meta: bool,
}

const NAMED: &[(Key, &str)] = &[
    (Key::LeftArrow, "Left"),
    (Key::RightArrow, "Right"),
    (Key::UpArrow, "Up"),
    (Key::DownArrow, "Down"),
    (Key::PageUp, "PageUp"),
    (Key::PageDown, "PageDown"),
    (Key::Home, "Home"),
    (Key::End, "End"),
    (Key::Space, "Space"),
    (Key::Return, "Enter"),
    (Key::Escape, "Escape"),
    (Key::Tab, "Tab"),
    (Key::Backspace, "Backspace"),
    (Key::Delete, "Delete"),
    (Key::F1, "F1"),
    (Key::F2, "F2"),
    (Key::F3, "F3"),
    (Key::F4, "F4"),
    (Key::F5, "F5"),
    (Key::F6, "F6"),
    (Key::F7, "F7"),
    (Key::F8, "F8"),
    (Key::F9, "F9"),
    (Key::F10, "F10"),
    (Key::F11, "F11"),
    (Key::F12, "F12"),
];

impl KeyPress {
    /// The press in the registry's notation, such as `Mod+Shift+Z`, or
    /// `None` for keys shortcuts cannot use (modifiers on their own, and
    /// symbols other than `.` and `,`).
    #[must_use]
    pub fn notation(&self) -> Option<String> {
        let mut chars = self.text.chars();
        let (first, rest) = (chars.next()?, chars.next());
        if rest.is_some() {
            return None;
        }
        let key = if let Some((_, name)) = NAMED.iter().find(|(key, _)| char::from(*key) == first) {
            (*name).to_owned()
        } else if first.is_ascii_alphanumeric() {
            first.to_ascii_uppercase().to_string()
        } else if first == '.' {
            "Period".to_owned()
        } else if first == ',' {
            "Comma".to_owned()
        } else if first == '+' {
            "Plus".to_owned()
        } else if first == '-' {
            "Minus".to_owned()
        } else {
            return None;
        };
        // Slint already swaps Command and Control on macOS, so its `control`
        // is the platform's main modifier everywhere.
        let (main, ctrl) = if cfg!(target_os = "macos") {
            (self.control, self.meta)
        } else {
            (self.control, false)
        };
        let mut parts = Vec::new();
        if main {
            parts.push("Mod");
        }
        if ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        // Shift is part of typing `+` on most keyboards, so it is not part
        // of the shortcut.
        if self.shift && key != "Plus" && key != "Minus" {
            parts.push("Shift");
        }
        parts.push(&key);
        Some(parts.join("+"))
    }

    /// Whether this is the system's Select all key ([`SELECT_ALL`]).
    #[must_use]
    pub fn is_select_all(&self) -> bool {
        self.notation().as_deref() == Some(SELECT_ALL.as_str())
    }
}

/// Every shortcut, mapped to its command or query: the registry's
/// defaults, with this computer's changes (`settings.set_shortcuts`).
#[derive(Debug)]
pub struct Keymap {
    map: HashMap<String, &'static Descriptor>,
    keys: HashMap<&'static str, Vec<String>>,
    /// The list keys (`opal_api::LIST_KEYS`), by key, apart: they work
    /// only while a list has the keyboard, so they share keys with
    /// commands.
    list: HashMap<String, &'static ListKey>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self::with_changes(&std::collections::BTreeMap::new())
    }
}

impl Keymap {
    /// The keymap of the registry's defaults.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The defaults with `changes`: each changed command's keys replace its
    /// defaults, and a key given to a changed command is taken from any
    /// command that had it by default.
    #[must_use]
    pub fn with_changes(changes: &std::collections::BTreeMap<String, Vec<String>>) -> Self {
        let mut keys: HashMap<&'static str, Vec<String>> = HashMap::new();
        for descriptor in registry().iter() {
            let id = descriptor.meta().id;
            let chosen = changes.get(id).cloned().unwrap_or_else(|| {
                descriptor
                    .meta()
                    .shortcuts
                    .iter()
                    .map(|s| s.as_str().to_owned())
                    .collect()
            });
            keys.insert(id, chosen);
        }
        let mut map = HashMap::new();
        // Defaults first, then changed commands, which win.
        for pass in [false, true] {
            for descriptor in registry().iter() {
                let id = descriptor.meta().id;
                if changes.contains_key(id) != pass {
                    continue;
                }
                for key in &keys[id] {
                    map.insert(key.clone(), descriptor);
                }
            }
        }
        // A key taken by a changed command no longer belongs to the other.
        for list in keys.values_mut() {
            list.retain(|key| map.contains_key(key));
        }
        for (id, list) in &mut keys {
            list.retain(|key| map.get(key).is_some_and(|d| d.meta().id == *id));
        }
        // The list keys, the same way among themselves.
        let chosen = |key: &ListKey| {
            changes.get(key.id).cloned().unwrap_or_else(|| {
                key.shortcuts
                    .iter()
                    .map(|s| s.as_str().to_owned())
                    .collect::<Vec<_>>()
            })
        };
        let mut list = HashMap::new();
        for pass in [false, true] {
            for key in LIST_KEYS {
                if changes.contains_key(key.id) != pass {
                    continue;
                }
                for notation in chosen(key) {
                    list.insert(notation, key);
                }
            }
        }
        for key in LIST_KEYS {
            let mut held = chosen(key);
            held.retain(|notation| list.get(notation).is_some_and(|k| k.id == key.id));
            keys.insert(key.id, held);
        }
        Self { map, keys, list }
    }

    /// The list key a key press stands for, while a list has the keyboard.
    #[must_use]
    pub fn lookup_list(&self, notation: &str) -> Option<&'static ListKey> {
        self.list.get(notation).copied().or_else(|| {
            // As for commands: away from macOS a key written with `Ctrl`
            // is pressed as `Mod`.
            let ctrl = notation.strip_prefix("Mod+")?;
            (!cfg!(target_os = "macos"))
                .then(|| self.list.get(&format!("Ctrl+{ctrl}")).copied())
                .flatten()
        })
    }

    /// The command or query a shortcut runs.
    #[must_use]
    pub fn lookup(&self, notation: &str) -> Option<&'static Descriptor> {
        self.map.get(notation).copied().or_else(|| {
            // Away from macOS the Ctrl key is the main modifier, so a
            // shortcut written with `Ctrl` is pressed as `Mod`.
            let ctrl = notation.strip_prefix("Mod+")?;
            (!cfg!(target_os = "macos"))
                .then(|| self.map.get(&format!("Ctrl+{ctrl}")).copied())
                .flatten()
        })
    }

    /// The first keys that run command `id`, as a menu item shows and
    /// answers them, or empty keys when it has none.
    #[must_use]
    pub fn menu_keys(&self, id: &str) -> slint::Keys {
        self.keys_for(id)
            .first()
            .and_then(|notation| menu_keys(notation))
            .unwrap_or_default()
    }
}

/// A shortcut in Opal's notation (`Mod+Shift+Z`) as Slint's keys, for a
/// menu item; `None` if Slint can't show it.
#[must_use]
pub fn menu_keys(notation: &str) -> Option<slint::Keys> {
    // Slint's `Control` is Command on macOS and its `Meta` is Control
    // there, as in `@keys`.
    let ctrl = if cfg!(target_os = "macos") {
        "Meta"
    } else {
        "Control"
    };
    let parts: Vec<&str> = notation
        .split('+')
        .map(|part| match part {
            "Mod" => "Control",
            "Ctrl" => ctrl,
            "Left" => "LeftArrow",
            "Right" => "RightArrow",
            "Up" => "UpArrow",
            "Down" => "DownArrow",
            "Enter" => "Return",
            "Plus" => "+",
            "Minus" => "-",
            digit if digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit() => match digit {
                "0" => "Digit0",
                "1" => "Digit1",
                "2" => "Digit2",
                "3" => "Digit3",
                "4" => "Digit4",
                "5" => "Digit5",
                "6" => "Digit6",
                "7" => "Digit7",
                "8" => "Digit8",
                _ => "Digit9",
            },
            other => other,
        })
        .collect();
    slint::Keys::from_parts(parts).ok()
}

impl Keymap {
    /// The keys that run command (or list key) `id`, in Opal's notation.
    #[must_use]
    pub fn keys_for(&self, id: &str) -> &[String] {
        self.keys.get(id).map_or(&[], Vec::as_slice)
    }
}

/// Shows `shortcut` the platform's way: `⌘⇧Z` on macOS, `Ctrl+Shift+Z`
/// elsewhere.
#[must_use]
pub fn display(text: &Localiser, shortcut: Shortcut) -> String {
    display_notation(text, shortcut.as_str())
}

/// Shows a shortcut in Opal's notation (`Mod+Shift+Z`) the platform's way.
#[must_use]
pub fn display_notation(text: &Localiser, notation: &str) -> String {
    let mac = cfg!(target_os = "macos");
    let modifier = |name: &str| {
        let id = format!("key-{}", name.to_ascii_lowercase());
        if mac {
            text.text(&format!("{id}-mac"))
        } else {
            text.text(&id)
        }
    };
    let parts: Vec<&str> = notation.split('+').collect();
    let (key, modifiers) = parts.split_last().map_or(("", &[][..]), |(k, m)| (*k, m));
    let named = match key {
        "Left" => Some("key-left"),
        "Right" => Some("key-right"),
        "Up" => Some("key-up"),
        "Down" => Some("key-down"),
        "PageUp" => Some("key-page-up"),
        "PageDown" => Some("key-page-down"),
        "Home" => Some("key-home"),
        "End" => Some("key-end"),
        "Space" => Some("key-space"),
        "Enter" => Some("key-enter"),
        "Escape" => Some("key-escape"),
        "Tab" => Some("key-tab"),
        "Backspace" => Some("key-backspace"),
        "Delete" => Some("key-delete"),
        "Period" => Some("key-period"),
        "Comma" => Some("key-comma"),
        "Plus" => Some("key-plus"),
        "Minus" => Some("key-minus"),
        _ => None,
    };
    let key = named.map_or_else(|| key.to_owned(), |id| text.text(id));
    let mut parts: Vec<String> = modifiers.iter().map(|m| modifier(m)).collect();
    parts.push(key);
    parts.join(if mac { "" } else { "+" })
}

/// All of a command's default shortcuts, the platform's way, joined with
/// commas.
#[must_use]
pub fn display_all(text: &Localiser, shortcuts: &[Shortcut]) -> String {
    shortcuts
        .iter()
        .map(|shortcut| display(text, *shortcut))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(text: impl Into<String>) -> KeyPress {
        KeyPress {
            text: text.into(),
            ..KeyPress::default()
        }
    }

    #[test]
    fn every_key_shows_in_a_menu() {
        let mut keys: Vec<String> = Shortcut::NAMED_KEYS
            .iter()
            .map(|k| (*k).to_owned())
            .collect();
        keys.extend(('A'..='Z').map(String::from));
        keys.extend(('0'..='9').map(String::from));
        keys.extend((1..=12).map(|n| format!("F{n}")));
        for key in keys {
            // Shift with a symbol or digit is a different key on each layout.
            for notation in [key.clone(), format!("Mod+Ctrl+Alt+{key}")] {
                assert!(
                    menu_keys(&notation).is_some(),
                    "{notation} has no menu keys"
                );
            }
        }
    }

    #[test]
    fn ctrl_shortcuts_are_pressed_with_the_main_modifier_elsewhere() {
        let keymap = Keymap::new();
        let display = keymap.lookup("Ctrl+Space").map(|d| d.meta().id);
        assert_eq!(display, Some("live.set_display_output"));
        let pressed = keymap.lookup("Mod+Space").map(|d| d.meta().id);
        if cfg!(target_os = "macos") {
            assert_eq!(pressed, None, "⌘Space is the computer’s own");
        } else {
            assert_eq!(pressed, Some("live.set_display_output"));
        }
    }

    #[test]
    fn select_all_is_the_system_key_and_nobody_else_s() {
        // Slint reports ⌘ on macOS, and Ctrl elsewhere, as `control`.
        let select_all = KeyPress {
            control: true,
            ..press("a")
        };
        assert!(select_all.is_select_all());
        assert!(!press("a").is_select_all());
        assert!(
            !KeyPress {
                shift: true,
                ..select_all.clone()
            }
            .is_select_all()
        );
        // No command or list key has it by default.
        let keymap = Keymap::new();
        assert!(keymap.lookup(SELECT_ALL.as_str()).is_none());
        assert!(keymap.lookup_list(SELECT_ALL.as_str()).is_none());
    }

    #[test]
    fn turns_presses_into_notation() {
        assert_eq!(
            press(char::from(Key::RightArrow).to_string()).notation(),
            Some("Right".into())
        );
        assert_eq!(press("b").notation(), Some("B".into()));
        let shift_b = KeyPress {
            shift: true,
            ..press("B")
        };
        assert_eq!(shift_b.notation(), Some("Shift+B".into()));
        let undo = KeyPress {
            control: true,
            ..press("z")
        };
        assert_eq!(undo.notation(), Some("Mod+Z".into()));
        let redo = KeyPress {
            control: true,
            shift: true,
            ..press("Z")
        };
        assert_eq!(redo.notation(), Some("Mod+Shift+Z".into()));
        assert_eq!(press("é").notation(), None);
        let plus = KeyPress {
            shift: true,
            ..press("+")
        };
        assert_eq!(plus.notation(), Some("Plus".into()));
        assert_eq!(press("-").notation(), Some("Minus".into()));
        assert_eq!(press("").notation(), None);
    }

    #[test]
    fn every_notation_the_keymap_uses_can_be_typed() {
        // Each default shortcut's key must be one a press can produce.
        for descriptor in registry().iter() {
            for shortcut in descriptor
                .meta()
                .shortcuts
                .iter()
                .chain(LIST_KEYS.iter().flat_map(|key| key.shortcuts))
            {
                let key = shortcut.key();
                let typeable = NAMED.iter().any(|(_, name)| *name == key)
                    || matches!(key, "Period" | "Comma" | "Plus" | "Minus")
                    || (key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()));
                assert!(typeable, "`{shortcut}` cannot be typed");
            }
        }
    }

    #[test]
    fn looks_up_the_registry_defaults() {
        let keymap = Keymap::new();
        assert_eq!(keymap.lookup("Right").unwrap().meta().id, "live.next_slide");
        assert_eq!(
            keymap.lookup("Period").unwrap().meta().id,
            "live.blank_to_black"
        );
        assert_eq!(keymap.lookup("Mod+Z").unwrap().meta().id, "edit.undo");
        assert!(
            keymap.lookup(PALETTE.as_str()).is_none(),
            "Mod+K is the palette's"
        );
    }

    #[test]
    fn changed_keys_replace_the_defaults_and_take_theirs() {
        let mut changes = std::collections::BTreeMap::new();
        // Space now goes to the next slide, and blanking has no keys.
        changes.insert("live.next_slide".to_owned(), vec!["Space".to_owned()]);
        changes.insert("live.blank_to_black".to_owned(), Vec::new());
        let keymap = Keymap::with_changes(&changes);
        assert_eq!(keymap.lookup("Space").unwrap().meta().id, "live.next_slide");
        assert!(
            keymap.lookup("Down").is_none(),
            "Down was next slide's default"
        );
        assert!(keymap.lookup("Period").is_none());
        assert_eq!(keymap.keys_for("live.next_slide"), ["Space"]);
        assert!(
            keymap.keys_for("live.unblank").is_empty(),
            "Space went to next slide"
        );
        assert_eq!(
            keymap.keys_for("live.previous_slide"),
            ["Up", "PageUp", "Left"]
        );
    }

    #[test]
    fn list_keys_share_keys_with_commands_but_not_each_other() {
        let keymap = Keymap::new();
        assert_eq!(keymap.lookup("Down").unwrap().meta().id, "live.next_slide");
        assert_eq!(keymap.lookup_list("Down").unwrap().id, "list.next");
        assert_eq!(keymap.lookup("Plus").unwrap().meta().id, "service.expand");
        let mut changes = std::collections::BTreeMap::new();
        changes.insert("list.rename".to_owned(), vec!["Enter".to_owned()]);
        let keymap = Keymap::with_changes(&changes);
        assert_eq!(keymap.lookup_list("Enter").unwrap().id, "list.rename");
        assert!(
            keymap.keys_for("list.show").is_empty(),
            "Enter went to rename"
        );
        assert!(keymap.lookup_list("F2").is_none());
        assert_eq!(
            keymap.keys_for("live.next_slide"),
            ["Down", "PageDown", "Right"]
        );
    }

    #[test]
    fn shows_shortcuts_the_platform_way() {
        let text = crate::text::localiser();
        let shown = display(&text, Shortcut::new("Mod+Shift+Z"));
        if cfg!(target_os = "macos") {
            assert_eq!(shown, "⌘⇧Z");
        } else {
            assert_eq!(shown, "Ctrl+Shift+Z");
        }
        assert_eq!(display(&text, Shortcut::new("PageDown")), "Page Down");
    }
}
