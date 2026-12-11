//! Moving around the words box: the keys that move by what is on screen
//! (lines, pages, the start and end of a line), clicks, and words and
//! lines chosen by double and triple clicks.
//!
//! The words box types into a hidden `TextInput`, whose own layout has no
//! formatting, so it can't know where a line on screen starts or what is
//! above the caret. Those moves are worked out here on the box's own
//! layout; every other key (typing, deleting, moving by a character or a
//! word, the start and end of the text) is the `TextInput`'s, as before.

use std::ops::Range;
use std::time::{Duration, Instant};

use unicode_segmentation::UnicodeSegmentation;

/// A move worked out on the box's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// A line up.
    LineUp,
    /// A line down.
    LineDown,
    /// A page up.
    PageUp,
    /// A page down.
    PageDown,
    /// The start of the line on screen.
    LineStart,
    /// The end of the line on screen.
    LineEnd,
    /// Deletes back to the start of the line on screen (Cmd+Backspace on
    /// macOS): the box selects it, and the `TextInput` deletes the
    /// selection.
    DeleteToLineStart,
}

/// The keys of one press, as Slint reports them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "the four modifier keys")]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Control (Command on macOS, as Slint reports it).
    pub control: bool,
    /// Alt (Option).
    pub alt: bool,
    /// Meta (the Control key on macOS).
    pub meta: bool,
}

/// The move key `key` makes with `modifiers`, if it is one the box works
/// out itself: the same keys a `TextInput` moves with by what is on
/// screen, on the same platforms (`apple`), so nothing else changes.
#[must_use]
pub fn shortcut(key: &str, modifiers: Modifiers, apple: bool) -> Option<Move> {
    use slint::platform::Key;
    let code = key.chars().next()?;
    let is = |k: Key| char::from(k) == code;
    let by_word = if apple {
        modifiers.alt && !modifiers.control && !modifiers.meta
    } else {
        modifiers.control && !modifiers.alt && !modifiers.meta
    };
    if by_word {
        // A word left or right, or the start or end of the paragraph:
        // the `TextInput`'s.
        return None;
    }
    if !apple && modifiers.control && !modifiers.alt && !modifiers.meta {
        // Control+Home and Control+End: the start and end of the text.
        return None;
    }
    if apple && modifiers.control {
        return if is(Key::LeftArrow) {
            Some(Move::LineStart)
        } else if is(Key::RightArrow) {
            Some(Move::LineEnd)
        } else if is(Key::Backspace) {
            Some(Move::DeleteToLineStart)
        } else {
            None
        };
    }
    if is(Key::UpArrow) {
        Some(Move::LineUp)
    } else if is(Key::DownArrow) {
        Some(Move::LineDown)
    } else if is(Key::PageUp) {
        Some(Move::PageUp)
    } else if is(Key::PageDown) {
        Some(Move::PageDown)
    } else if !apple && is(Key::Home) {
        Some(Move::LineStart)
    } else if !apple && is(Key::End) {
        Some(Move::LineEnd)
    } else {
        None
    }
}

/// The word at byte `offset` of `text`: the first one ending at or after
/// it, when it has begun; else the stretch from the word before to the
/// word after (as a `TextInput` chooses one).
fn word_at(text: &str, offset: usize) -> Range<usize> {
    let mut words = text
        .unicode_word_indices()
        .map(|(start, word)| start..start + word.len());
    match words.find(|word| word.end >= offset) {
        Some(word) if word.start <= offset => word,
        _ => {
            let before = text
                .unicode_word_indices()
                .take_while(|(start, _)| *start <= offset)
                .last()
                .map_or(0, |(start, _)| start);
            let after = text
                .unicode_word_indices()
                .find(|(start, word)| start + word.len() >= offset)
                .map_or(text.len(), |(start, word)| start + word.len());
            before..after
        }
    }
}

/// `anchor..cursor`, either way round, widened to whole words.
#[must_use]
pub fn words(text: &str, anchor: usize, cursor: usize) -> (usize, usize) {
    let (a, c) = (word_at(text, anchor), word_at(text, cursor));
    if anchor <= cursor {
        (a.start, c.end)
    } else {
        (a.end, c.start)
    }
}

/// `anchor..cursor`, either way round, widened to whole lines (between
/// line breaks).
#[must_use]
pub fn lines(text: &str, anchor: usize, cursor: usize) -> (usize, usize) {
    let start = |at: usize| text[..at.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    let end = |at: usize| {
        let at = at.min(text.len());
        text[at..].find('\n').map_or(text.len(), |i| at + i)
    };
    if anchor <= cursor {
        (start(anchor), end(cursor))
    } else {
        (end(anchor), start(cursor))
    }
}

/// How far the pointer may move between the presses of a double click.
const CLICK_DISTANCE: f32 = 4.0;

/// Counts clicks: one, two (a word) or three (a line), then round again.
#[derive(Debug, Default)]
pub struct Clicks {
    last: Option<(Instant, f32, f32)>,
    count: u8,
}

impl Clicks {
    /// A press at `(x, y)` at time `now`, with the system's double-click
    /// time `interval`: how many clicks it makes, 1 to 3.
    pub fn press(&mut self, now: Instant, (x, y): (f32, f32), interval: Duration) -> u8 {
        let again = self.last.is_some_and(|(then, px, py)| {
            now.duration_since(then) <= interval
                && (x - px).abs() <= CLICK_DISTANCE
                && (y - py).abs() <= CLICK_DISTANCE
        });
        self.count = if again { self.count % 3 + 1 } else { 1 };
        self.last = Some((now, x, y));
        self.count
    }
}

/// The system's double-click time.
#[must_use]
pub fn double_click_time() -> Duration {
    #[cfg(target_os = "macos")]
    {
        let seconds = objc2_app_kit::NSEvent::doubleClickInterval();
        if seconds.is_finite() && seconds > 0.0 {
            return Duration::from_secs_f64(seconds);
        }
    }
    Duration::from_millis(500)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers {
        shift: false,
        control: false,
        alt: false,
        meta: false,
    };

    fn key(k: slint::platform::Key) -> String {
        char::from(k).to_string()
    }

    #[test]
    fn the_box_moves_by_lines_pages_and_line_ends() {
        use slint::platform::Key;
        for apple in [true, false] {
            assert_eq!(
                shortcut(&key(Key::UpArrow), NONE, apple),
                Some(Move::LineUp)
            );
            let shift = Modifiers {
                shift: true,
                ..NONE
            };
            assert_eq!(
                shortcut(&key(Key::DownArrow), shift, apple),
                Some(Move::LineDown)
            );
            assert_eq!(shortcut(&key(Key::PageUp), NONE, apple), Some(Move::PageUp));
            assert_eq!(
                shortcut(&key(Key::PageDown), NONE, apple),
                Some(Move::PageDown)
            );
            // Characters, words and paragraphs stay the `TextInput`'s.
            assert_eq!(shortcut(&key(Key::LeftArrow), NONE, apple), None);
            assert_eq!(shortcut("a", NONE, apple), None);
            assert_eq!(shortcut(&key(Key::Tab), NONE, apple), None);
        }
        let option = Modifiers { alt: true, ..NONE };
        assert_eq!(shortcut(&key(Key::UpArrow), option, true), None);
        let command = Modifiers {
            control: true,
            ..NONE
        };
        assert_eq!(
            shortcut(&key(Key::LeftArrow), command, true),
            Some(Move::LineStart)
        );
        assert_eq!(
            shortcut(&key(Key::RightArrow), command, true),
            Some(Move::LineEnd)
        );
        assert_eq!(
            shortcut(&key(Key::Backspace), command, true),
            Some(Move::DeleteToLineStart)
        );
        assert_eq!(shortcut(&key(Key::UpArrow), command, true), None);
        // Home and End: the line on Windows and Linux; nothing on macOS.
        assert_eq!(
            shortcut(&key(Key::Home), NONE, false),
            Some(Move::LineStart)
        );
        assert_eq!(shortcut(&key(Key::End), NONE, false), Some(Move::LineEnd));
        assert_eq!(shortcut(&key(Key::Home), NONE, true), None);
        assert_eq!(shortcut(&key(Key::Home), command, false), None);
        assert_eq!(shortcut(&key(Key::LeftArrow), command, false), None);
    }

    #[test]
    fn double_and_triple_clicks_choose_words_and_lines() {
        assert_eq!(words("foo bar", 1, 1), (0, 3));
        assert_eq!(words("foo bar", 3, 3), (0, 3));
        assert_eq!(words("foo bar", 4, 4), (4, 7));
        assert_eq!(words("foo   bar", 5, 5), (0, 9));
        assert_eq!(words("foo bar", 6, 1), (7, 0));
        assert_eq!(lines("one\ntwo\nthree", 5, 5), (4, 7));
        assert_eq!(lines("one\ntwo\nthree", 1, 9), (0, 13));
        assert_eq!(lines("one\ntwo", 7, 1), (7, 0));
        assert_eq!(lines("one", 9, 9), (0, 3));
    }

    #[test]
    fn clicks_count_to_three_and_start_again() {
        let mut clicks = Clicks::default();
        let start = Instant::now();
        let soon = |ms| start + Duration::from_millis(ms);
        let interval = Duration::from_millis(500);
        assert_eq!(clicks.press(start, (10.0, 10.0), interval), 1);
        assert_eq!(clicks.press(soon(200), (11.0, 10.0), interval), 2);
        assert_eq!(clicks.press(soon(400), (11.0, 11.0), interval), 3);
        assert_eq!(clicks.press(soon(600), (11.0, 11.0), interval), 1);
        // Too late, or too far away: a new click.
        assert_eq!(clicks.press(soon(1500), (11.0, 11.0), interval), 1);
        assert_eq!(clicks.press(soon(1600), (40.0, 11.0), interval), 1);
    }
}
