//! What spell checking needs outside the windows: the core's port to the
//! spell checker, and which parts of a field's text are words to check.

use std::ops::Range;

/// The spell checker as the core reaches it (`spelling.languages`,
/// `spelling.ignore`, `spelling.learn`): the same checker the text fields
/// use, so a word ignored through MCP stops being underlined too.
#[derive(Debug, Clone)]
pub struct SpellPort(pub opal_spell::Checker);

impl opal_core::ports::SpellPort for SpellPort {
    fn languages(&self) -> opal_api::SpellingLanguages {
        let languages = self.0.languages();
        opal_api::SpellingLanguages {
            available: languages.available,
            system: languages.system,
            languages: languages
                .languages
                .into_iter()
                .map(|language| opal_api::SpellingLanguage {
                    tag: language.tag,
                    name: language.name,
                })
                .collect(),
        }
    }

    fn ignore(&self, word: &str) {
        self.0.ignore(word);
    }

    fn learn(&self, word: &str) {
        self.0.learn(word);
    }
}

/// The parts of a line of song words that are not words: chords in
/// brackets (`[G]`, `[D/F#]`, and anything else in brackets, such as an
/// optional break's `[---]`), and the backslash before a `[` or `\` typed
/// as itself. A `[` with no `]` after it on the line is a bracket.
#[must_use]
pub fn chords_in(line: &str) -> Vec<Range<usize>> {
    let mut hidden = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => {
                if chars
                    .peek()
                    .is_some_and(|&(_, next)| next == '[' || next == '\\')
                {
                    hidden.push(at..at + 1);
                    chars.next();
                }
            }
            '[' => {
                if let Some(close) = line[at..].find(']') {
                    let end = at + close + 1;
                    hidden.push(at..end);
                    while chars.peek().is_some_and(|&(next, _)| next < end) {
                        chars.next();
                    }
                }
            }
            _ => {}
        }
    }
    hidden
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_and_escapes_are_hidden() {
        let line = r"The [G]river hums, the [C/E]fields \[sic] still";
        let hidden: Vec<&str> = chords_in(line).into_iter().map(|r| &line[r]).collect();
        assert_eq!(hidden, ["[G]", "[C/E]", "\\"]);
        assert_eq!(chords_in("[---]"), vec![0..5]);
        assert_eq!(chords_in("an open [ bracket"), []);
    }

    #[test]
    fn a_chord_inside_a_word_leaves_the_word_whole() {
        let line = "gl[G]owing lanturn";
        let words = opal_spell::words(line, &chords_in(line), opal_spell::Script::Latin);
        let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["glowing", "lanturn"]);
    }
}
