//! Section jump keys: typing `V` `1` shows verse 1, `C` the next chorus.
//!
//! Keys are collected until the typed key can only mean one thing, or
//! typing pauses, then sent as `live.go_to_section`. Only while the loaded
//! slides have sections; otherwise the letters stay ordinary shortcuts.

use std::time::Duration;

use opal_api::{Command, GoToSection, LiveItem};

use super::Operator;

/// How long to wait for more of a key, such as the `1` after `V`.
const PAUSE: Duration = Duration::from_millis(600);

/// The letters section keys start with.
pub(super) const LETTERS: &str = "VCPBIEGNO";

/// What to do with `typed` given the loaded item: send it now, wait for
/// more, or nothing (no section could match).
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Typed {
    Send,
    Wait,
    Nothing,
}

/// Whether `typed` can still become a longer key, and whether it matches a
/// section as it is.
pub(super) fn judge(item: &LiveItem, typed: &str) -> Typed {
    let full = if typed.chars().all(|c| c.is_ascii_digit()) {
        format!("V{typed}")
    } else {
        typed.to_owned()
    };
    let longer = item
        .sections
        .iter()
        .any(|s| s.key.len() > full.len() && s.key.starts_with(full.as_str()));
    let now = item.find_section(None, typed).is_some();
    match (now, longer) {
        (_, true) => Typed::Wait,
        (true, false) => Typed::Send,
        (false, false) => Typed::Nothing,
    }
}

impl Operator {
    /// Takes a key press in shortcut notation as part of a section jump
    /// key. Returns whether it was one.
    pub(super) fn jump_typed(&self, notation: &str) -> bool {
        let mut chars = notation.chars();
        let (Some(key), None) = (chars.next(), chars.next()) else {
            return false;
        };
        let item = {
            let view = self.view.borrow();
            match view.live.as_ref().and_then(|live| live.item.clone()) {
                Some(item) if !item.sections.is_empty() => item,
                _ => return false,
            }
        };
        let typed = {
            let mut typed = self.jump.borrow_mut();
            if LETTERS.contains(key) {
                // A letter starts a new key.
                *typed = key.to_string();
            } else if key.is_ascii_digit() {
                typed.push(key);
            } else {
                return false;
            }
            typed.clone()
        };
        match judge(&item, &typed) {
            Typed::Send => self.send_jump(),
            Typed::Wait => {
                let weak = self.this.clone();
                self.jump_timer
                    .start(slint::TimerMode::SingleShot, PAUSE, move || {
                        opal_crash::guard(|| {
                            if let Some(operator) = weak.upgrade() {
                                operator.send_jump();
                            }
                        });
                    });
            }
            Typed::Nothing => {
                self.jump.borrow_mut().clear();
                self.jump_timer.stop();
            }
        }
        true
    }

    fn send_jump(&self) {
        self.jump_timer.stop();
        let key = std::mem::take(&mut *self.jump.borrow_mut());
        let found = self
            .view
            .borrow()
            .live
            .as_ref()
            .and_then(|live| live.item.as_ref())
            .is_some_and(|item| item.find_section(None, &key).is_some());
        if found {
            self.dispatch(Command::GoToSection(GoToSection { key }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opal_api::LiveSection;

    fn item(keys: &[&str]) -> LiveItem {
        LiveItem {
            path: String::new(),
            without_theme: false,
            loop_slides: Vec::new(),
            title: String::new(),
            variation: None,
            languages: Vec::new(),
            theme: None,
            plays: false,
            page_media: false,
            feed_kind: None,
            feed: None,
            tracks: Vec::new(),
            shown_in: None,
            pictured: None,
            animated: Vec::new(),
            builds: Vec::new(),
            undrawn: Vec::new(),
            stand_ins: Vec::new(),
            fonts_missing: Vec::new(),
            sections: keys
                .iter()
                .enumerate()
                .map(|(i, key)| LiveSection {
                    id: key.to_lowercase(),
                    kind: String::new(),
                    label: None,
                    key: (*key).into(),
                    start: i,
                    count: 1,
                    tags: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn waits_only_while_a_longer_key_could_follow() {
        let song = item(&["V1", "C", "V2", "V12", "R"]);
        assert_eq!(judge(&song, "C"), Typed::Send);
        assert_eq!(judge(&song, "R"), Typed::Send);
        assert_eq!(judge(&song, "V"), Typed::Wait);
        assert_eq!(judge(&song, "V1"), Typed::Wait);
        assert_eq!(judge(&song, "V12"), Typed::Send);
        assert_eq!(judge(&song, "2"), Typed::Send);
        assert_eq!(judge(&song, "T"), Typed::Nothing);
        assert_eq!(judge(&song, "V3"), Typed::Nothing);
    }
}
