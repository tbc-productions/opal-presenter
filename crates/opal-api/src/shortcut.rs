//! Default keyboard shortcuts, in a platform-neutral notation.

use std::fmt;

/// A default keyboard shortcut such as `Mod+Shift+Z`.
///
/// The notation is zero or more modifiers followed by one key, joined by `+`:
///
/// - Modifiers, in this order: `Mod` (Command on macOS, Ctrl elsewhere),
///   `Ctrl`, `Alt` (Option on macOS) and `Shift`.
/// - Keys: a capital letter `A`–`Z`, a digit `0`–`9`, `F1`–`F12`, or one of
///   [`Shortcut::NAMED_KEYS`].
///
/// The interface turns this into Slint key handling and shows it with the
/// platform's own symbols. Users can rebind shortcuts later; this is only the
/// default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Shortcut(&'static str);

impl Shortcut {
    /// Modifiers, in the order they must appear.
    pub const MODIFIERS: [&'static str; 4] = ["Mod", "Ctrl", "Alt", "Shift"];

    /// Named keys, besides letters, digits and function keys.
    pub const NAMED_KEYS: [&'static str; 18] = [
        "Left",
        "Right",
        "Up",
        "Down",
        "PageUp",
        "PageDown",
        "Home",
        "End",
        "Space",
        "Enter",
        "Escape",
        "Tab",
        "Backspace",
        "Delete",
        "Period",
        "Comma",
        "Plus",
        "Minus",
    ];

    /// Wraps a shortcut written in the notation above. Use
    /// [`Shortcut::validate`] to check it; the registry tests check every
    /// default.
    #[must_use]
    pub const fn new(notation: &'static str) -> Self {
        Self(notation)
    }

    /// The shortcut as written, for example `Mod+Z`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// The modifiers, in order.
    pub fn modifiers(self) -> impl Iterator<Item = &'static str> {
        let parts: Vec<&'static str> = self.0.split('+').collect();
        let count = parts.len().saturating_sub(1);
        parts.into_iter().take(count)
    }

    /// The key, without modifiers.
    #[must_use]
    pub fn key(self) -> &'static str {
        self.0.rsplit('+').next().unwrap_or(self.0)
    }

    /// Checks the notation, explaining the first problem found.
    pub fn validate(self) -> Result<(), String> {
        let key = self.key();
        let key_ok = Self::NAMED_KEYS.contains(&key)
            || (key.len() == 1
                && key
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
            || key
                .strip_prefix('F')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=12).contains(&n));
        if !key_ok {
            return Err(format!("`{}` has an unknown key `{key}`", self.0));
        }
        let mut last = None;
        for modifier in self.modifiers() {
            let Some(position) = Self::MODIFIERS.iter().position(|m| *m == modifier) else {
                return Err(format!("`{}` has an unknown modifier `{modifier}`", self.0));
            };
            if last.is_some_and(|last| position <= last) {
                return Err(format!(
                    "`{}` repeats a modifier or lists them out of order",
                    self.0
                ));
            }
            last = Some(position);
        }
        Ok(())
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::Shortcut;

    #[test]
    fn accepts_well_formed_shortcuts() {
        for ok in [
            "Right",
            "B",
            "7",
            "F12",
            "Mod+Z",
            "Mod+Shift+Z",
            "Ctrl+Alt+Delete",
        ] {
            assert_eq!(Shortcut::new(ok).validate(), Ok(()), "{ok}");
        }
    }

    #[test]
    fn rejects_malformed_shortcuts() {
        for bad in [
            "b",
            "Shift+Mod+Z",
            "Mod+Mod+Z",
            "Cmd+Z",
            "F13",
            "Mod+",
            "",
            "RightArrow",
        ] {
            assert!(Shortcut::new(bad).validate().is_err(), "{bad}");
        }
    }

    #[test]
    fn splits_modifiers_and_key() {
        let shortcut = Shortcut::new("Mod+Shift+Z");
        assert_eq!(shortcut.modifiers().collect::<Vec<_>>(), ["Mod", "Shift"]);
        assert_eq!(shortcut.key(), "Z");
        assert_eq!(Shortcut::new("Left").modifiers().count(), 0);
    }
}
