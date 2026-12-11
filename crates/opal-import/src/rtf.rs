//! The words in Rich Text Format, without the formatting.
//!
//! EasyWorship keeps slide text as RTF. Only what the words
//! need is read, from the RTF 1.9 specification: groups, control words and
//! symbols, `\par` and `\line` as line breaks, `\tab`, `\'hh` bytes in the
//! document's code page (Windows-1252 unless `\ansicpg` names UTF-8),
//! `\uN` with its `\ucN` replacement characters, and the destinations that
//! hold no words (font and colour tables, style sheets, document
//! information, pictures, field instructions and any `\*` destination),
//! which are skipped.

use crate::decode::windows_1252;

/// Destinations whose contents are not part of the words.
const SKIPPED: [&str; 12] = [
    "fonttbl",
    "colortbl",
    "stylesheet",
    "info",
    "pict",
    "fldinst",
    "listtable",
    "listoverridetable",
    "rsidtbl",
    "generator",
    "xmlnstbl",
    "themedata",
];

/// One group's state, restored when the group ends.
#[derive(Clone, Copy)]
struct State {
    /// Inside a destination whose text is skipped.
    skip: bool,
    /// Replacement characters after `\uN` (`\ucN`).
    fallback: usize,
}

/// The words in `rtf`, with lines separated by `\n`. Text that is not RTF
/// is returned as it is.
#[must_use]
pub fn plain_text(rtf: &str) -> String {
    if !rtf.trim_start().starts_with("{\\rtf") {
        return rtf.to_owned();
    }
    let mut reader = Reader {
        chars: rtf.chars().collect(),
        at: 0,
        out: String::new(),
        utf8: false,
        pending: Vec::new(),
    };
    reader.read();
    reader.finish()
}

struct Reader {
    chars: Vec<char>,
    at: usize,
    out: String,
    /// `\ansicpg65001`: `\'hh` bytes are UTF-8.
    utf8: bool,
    /// `\'hh` bytes not yet turned into characters (UTF-8 sequences).
    pending: Vec<u8>,
}

impl Reader {
    fn read(&mut self) {
        let mut stack: Vec<State> = Vec::new();
        let mut state = State {
            skip: false,
            fallback: 1,
        };
        // Characters still to skip after a `\uN`.
        let mut to_skip = 0;
        while let Some(&c) = self.chars.get(self.at) {
            self.at += 1;
            match c {
                '{' => {
                    stack.push(state);
                    // `{\*\name …}`: a destination Opal may not know.
                    if self.peek_str("\\*") {
                        state.skip = true;
                    }
                }
                '}' => {
                    self.flush();
                    state = stack.pop().unwrap_or(state);
                    to_skip = 0;
                }
                '\\' => {
                    if to_skip > 0 {
                        // A replacement for `\uN` may itself be `\'hh`.
                        if self.peek_str("'") {
                            self.at += 3;
                        } else {
                            self.control_word();
                        }
                        to_skip -= 1;
                        continue;
                    }
                    match self.control(&mut state) {
                        Control::Unicode(ch) => {
                            to_skip = state.fallback;
                            if !state.skip {
                                self.flush();
                                self.out.push(ch);
                            }
                        }
                        Control::Byte(byte) => {
                            if !state.skip {
                                self.pending.push(byte);
                                if !self.utf8 {
                                    self.flush();
                                }
                            }
                        }
                        Control::Text(text) => {
                            if !state.skip {
                                self.flush();
                                self.out.push_str(text);
                            }
                        }
                        Control::None => {}
                    }
                }
                '\r' | '\n' => {}
                _ => {
                    if to_skip > 0 {
                        to_skip -= 1;
                    } else if !state.skip {
                        self.flush();
                        self.out.push(c);
                    }
                }
            }
        }
        self.flush();
    }

    fn peek_str(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(i, c)| self.chars.get(self.at + i) == Some(&c))
    }

    /// Reads a control word's name and number; returns them.
    fn control_word(&mut self) -> (String, Option<i32>) {
        let mut name = String::new();
        while let Some(&c) = self.chars.get(self.at)
            && c.is_ascii_alphabetic()
        {
            name.push(c);
            self.at += 1;
        }
        if name.is_empty() {
            // A control symbol: one character.
            if let Some(&c) = self.chars.get(self.at) {
                self.at += 1;
                name.push(c);
            }
            return (name, None);
        }
        let mut number = String::new();
        if self.chars.get(self.at) == Some(&'-') {
            number.push('-');
            self.at += 1;
        }
        while let Some(&c) = self.chars.get(self.at)
            && c.is_ascii_digit()
        {
            number.push(c);
            self.at += 1;
        }
        // One space ends a control word and is part of it.
        if self.chars.get(self.at) == Some(&' ') {
            self.at += 1;
        }
        (name, number.parse().ok())
    }

    fn control(&mut self, state: &mut State) -> Control {
        if self.peek_str("'") {
            self.at += 1;
            let hex: String = self.chars.iter().skip(self.at).take(2).collect();
            self.at += hex.len();
            return u8::from_str_radix(&hex, 16).map_or(Control::None, Control::Byte);
        }
        let (name, number) = self.control_word();
        match name.as_str() {
            "par" | "line" | "sect" | "page" => Control::Text("\n"),
            "tab" => Control::Text("\t"),
            "\\" => Control::Text("\\"),
            "{" => Control::Text("{"),
            "}" => Control::Text("}"),
            "~" => Control::Text("\u{a0}"),
            "-" => Control::None,
            "_" => Control::Text("\u{2011}"),
            "emdash" => Control::Text("—"),
            "endash" => Control::Text("–"),
            "lquote" => Control::Text("‘"),
            "rquote" => Control::Text("’"),
            "ldblquote" => Control::Text("“"),
            "rdblquote" => Control::Text("”"),
            "bullet" => Control::Text("•"),
            "ansicpg" => {
                self.utf8 = number == Some(65001);
                Control::None
            }
            "uc" => {
                state.fallback = number.and_then(|n| usize::try_from(n).ok()).unwrap_or(1);
                Control::None
            }
            "u" => {
                // Negative numbers are the signed form of 16-bit values.
                let value = number.map(|n| if n < 0 { n + 65_536 } else { n });
                value
                    .and_then(|n| u32::try_from(n).ok())
                    .and_then(char::from_u32)
                    .map_or(Control::None, Control::Unicode)
            }
            name if SKIPPED.contains(&name) => {
                state.skip = true;
                Control::None
            }
            _ => Control::None,
        }
    }

    /// Turns pending `\'hh` bytes into characters.
    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let bytes = std::mem::take(&mut self.pending);
        if self.utf8 {
            self.out.push_str(&String::from_utf8_lossy(&bytes));
        } else {
            self.out.extend(bytes.iter().map(|&b| windows_1252(b)));
        }
    }

    /// The words, with spaces at line ends and empty lines at the end
    /// removed.
    fn finish(self) -> String {
        let lines: Vec<&str> = self.out.split('\n').map(str::trim_end).collect();
        lines.join("\n").trim_end_matches('\n').to_owned()
    }
}

enum Control {
    None,
    Text(&'static str),
    Byte(u8),
    Unicode(char),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_from_a_slide_with_ignorable_groups() {
        let rtf = r"{\rtf1\prortf1\ansi\ansicpg1252\uc1\htmautsp\deff2{\fonttbl{\f0\fcharset0 Times New Roman;}{\f3\fcharset0 Helvetica;}}{\colortbl;\red0\green0\blue0;}\loch\hich\dbch\pard\slleading0\plain\ltrpar\itap0{\lang1033\fs120\f3\cf1 \cf1\ql{\f3 {\cf2\ltrch Amazing grace! How sweet the sound}\li0\sa0\sb0\fi0\qc\par}";
        let rtf = format!("{rtf}\r\n}}\r\n}}");
        assert_eq!(plain_text(&rtf), "Amazing grace! How sweet the sound");
    }

    #[test]
    fn lines_bytes_and_unicode() {
        let rtf = r"{\rtf1\ansi\ansicpg1252 Caf\'e9 \u8217?s\par second\line third\tab x{\*\unknown skipped}{\info{\title no}}}";
        assert_eq!(plain_text(rtf), "Café ’s\nsecond\nthird\tx");
    }

    #[test]
    fn utf8_code_page_and_escapes() {
        let rtf = r"{\rtf1\ansi\ansicpg65001 Gr\'c3\'bc\'c3\'9f \{1\} back\\slash\uc2\u21704 xxok}";
        assert_eq!(plain_text(rtf), "Grüß {1} back\\slash\u{54c8}ok");
    }

    #[test]
    fn text_that_is_not_rtf_is_unchanged() {
        assert_eq!(plain_text("Just words"), "Just words");
    }
}
