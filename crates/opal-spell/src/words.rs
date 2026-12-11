//! Finding the words in a piece of text that a spell checker should see.
//!
//! The rules are Opal's own and the same on every computer, so what gets
//! underlined doesn't depend on how each system splits words:
//!
//! - A word is a run of letters, with apostrophes (`'` or `’`) inside it
//!   (“don’t”). Apostrophes at either end are left off.
//! - Hyphens split words: each part of “well-worn” is checked on its own.
//! - Words with a digit in them (“3rd”, “V1”), words in capitals (“CCLI”)
//!   and single letters are skipped.
//! - A run of text with no spaces in it that looks like an address (“www.”,
//!   “://”, “@”, a slash or an underscore) is skipped whole.
//! - Words in a script other than the language's (Cyrillic words when
//!   checking English, say) are skipped, as are scripts written without
//!   spaces between words, such as Chinese, Japanese and Thai.
//! - Hidden ranges (chords in song words, say) are left out as if they
//!   weren't there, so “gr\[G\]ace” is the one word “grace”.

use std::ops::Range;

/// One word to check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    /// Where it is in the text, in bytes, from its first letter to the end
    /// of its last, hidden ranges inside it included.
    pub range: Range<usize>,
    /// The word itself, without anything hidden inside it.
    pub text: String,
}

/// The writing system a word or a language uses, as far as checking goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    /// Latin letters, with their accented forms.
    Latin,
    /// Greek.
    Greek,
    /// Cyrillic.
    Cyrillic,
    /// Hebrew.
    Hebrew,
    /// Arabic.
    Arabic,
    /// Anything else, including scripts written without spaces.
    Other,
}

impl Script {
    /// The script a letter is in.
    #[must_use]
    pub fn of(c: char) -> Self {
        match u32::from(c) {
            0x0041..=0x005A
            | 0x0061..=0x007A
            | 0x00C0..=0x024F
            | 0x1E00..=0x1EFF
            | 0x2C60..=0x2C7F
            | 0xA720..=0xA7FF => Self::Latin,
            0x0370..=0x03FF | 0x1F00..=0x1FFF => Self::Greek,
            0x0400..=0x052F | 0x2DE0..=0x2DFF | 0xA640..=0xA69F => Self::Cyrillic,
            0x0590..=0x05FF => Self::Hebrew,
            0x0600..=0x06FF | 0x0750..=0x077F => Self::Arabic,
            _ => Self::Other,
        }
    }

    /// The script a language (a tag such as `en-AU` or `ru`) is written in.
    #[must_use]
    pub fn of_language(tag: &str) -> Self {
        let language = tag
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        // Serbian, among others, is also written in Latin letters.
        if tag.contains("Latn") {
            return Self::Latin;
        }
        match language.as_str() {
            "el" => Self::Greek,
            "ru" | "uk" | "be" | "bg" | "mk" | "sr" | "kk" | "ky" | "mn" | "tg" | "tt" => {
                Self::Cyrillic
            }
            "he" | "yi" => Self::Hebrew,
            "ar" | "fa" | "ur" | "ps" => Self::Arabic,
            "zh" | "ja" | "th" | "ko" | "hi" | "bn" | "ta" | "te" | "km" | "lo" | "my" => {
                Self::Other
            }
            _ => Self::Latin,
        }
    }
}

/// Whether `c` is an apostrophe, straight or curly.
#[must_use]
pub const fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’' | 'ʼ')
}

/// The words in `text` that a checker for a language written in `script`
/// should be asked about, in order. `hidden` ranges (in bytes, in order or
/// not) are skipped as if they weren't there.
#[must_use]
pub fn words(text: &str, hidden: &[Range<usize>], script: Script) -> Vec<Word> {
    // The characters that can be seen, with where each starts.
    let visible: Vec<(usize, char)> = text
        .char_indices()
        .filter(|(at, _)| !hidden.iter().any(|range| range.contains(at)))
        .collect();
    let mut found = Vec::new();
    // Each run of characters between spaces.
    let mut start = 0;
    while start < visible.len() {
        if visible[start].1.is_whitespace() {
            start += 1;
            continue;
        }
        let mut end = start;
        while end < visible.len() && !visible[end].1.is_whitespace() {
            end += 1;
        }
        let chunk = &visible[start..end];
        if !looks_like_an_address(chunk) {
            words_in_chunk(text, chunk, script, &mut found);
        }
        start = end;
    }
    found
}

fn looks_like_an_address(chunk: &[(usize, char)]) -> bool {
    let text: String = chunk.iter().map(|(_, c)| c).collect();
    let lower = text.to_lowercase();
    lower.contains("://")
        || lower.starts_with("www.")
        || text.contains(['@', '/', '\\', '_'])
        // A dot between letters: a file name or a web address.
        || chunk.windows(3).any(|w| {
            w[1].1 == '.' && w[0].1.is_alphanumeric() && w[2].1.is_alphanumeric()
        })
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

fn words_in_chunk(text: &str, chunk: &[(usize, char)], script: Script, found: &mut Vec<Word>) {
    let mut i = 0;
    while i < chunk.len() {
        if !is_word_char(chunk[i].1) && !is_mark(chunk[i].1) {
            i += 1;
            continue;
        }
        // A run of letters, digits and marks, with apostrophes between them.
        let mut end = i;
        loop {
            while end < chunk.len() && (is_word_char(chunk[end].1) || is_mark(chunk[end].1)) {
                end += 1;
            }
            if end + 1 < chunk.len()
                && is_apostrophe(chunk[end].1)
                && is_word_char(chunk[end + 1].1)
            {
                end += 1;
                continue;
            }
            break;
        }
        let run = &chunk[i..end];
        if let Some(word) = checkable(text, run, script) {
            found.push(word);
        }
        i = end;
    }
}

/// Combining marks (accents typed separately) belong to the letter before.
fn is_mark(c: char) -> bool {
    matches!(u32::from(c), 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF)
}

fn checkable(text: &str, run: &[(usize, char)], script: Script) -> Option<Word> {
    let word: String = run.iter().map(|(_, c)| c).collect();
    let letters = || word.chars().filter(|c| c.is_alphabetic());
    if word.chars().any(char::is_numeric) || letters().count() < 2 {
        return None;
    }
    if letters().all(char::is_uppercase) {
        return None;
    }
    if script == Script::Other || letters().any(|c| Script::of(c) != script) {
        return None;
    }
    let (first, _) = run[0];
    let (last, last_char) = run[run.len() - 1];
    debug_assert!(text.is_char_boundary(first));
    Some(Word {
        range: first..last + last_char.len_utf8(),
        text: word,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn latin(text: &str) -> Vec<&str> {
        words(text, &[], Script::Latin)
            .into_iter()
            .map(|w| &text[w.range])
            .collect()
    }

    #[test]
    fn words_are_letters_between_spaces_and_punctuation() {
        assert_eq!(
            latin("Shine, bright lantern! Over the hills."),
            ["Shine", "bright", "lantern", "Over", "the", "hills"]
        );
    }

    #[test]
    fn apostrophes_inside_a_word_belong_to_it_straight_or_curly() {
        assert_eq!(latin("don't wander"), ["don't", "wander"]);
        assert_eq!(latin("we’re singin’ ’round"), ["we’re", "singin", "round"]);
        let found = words("can’t", &[], Script::Latin);
        assert_eq!(found[0].text, "can’t");
        assert_eq!(found[0].range, 0.."can’t".len());
    }

    #[test]
    fn hyphens_split_words() {
        assert_eq!(latin("a well-worn path"), ["well", "worn", "path"]);
        assert_eq!(latin("dawn—and dusk"), ["dawn", "and", "dusk"]);
    }

    #[test]
    fn numbers_capitals_and_single_letters_are_skipped() {
        assert_eq!(latin("V1 3rd 42 CCLI OK I a mornin"), ["mornin"]);
        assert_eq!(latin("Hallelujah HALLELUJAH"), ["Hallelujah"]);
    }

    #[test]
    fn addresses_are_skipped_whole() {
        assert_eq!(
            latin("see www.example.org or me@example.org or https://x.y/z here"),
            ["see", "or", "or", "here"]
        );
        assert_eq!(latin("song_file.txt and C:\\Music"), ["and"]);
    }

    #[test]
    fn other_scripts_are_skipped() {
        assert_eq!(latin("Привет morning καλημέρα 你好"), ["morning"]);
        let cyrillic: Vec<_> = words("Привет morning", &[], Script::Cyrillic)
            .into_iter()
            .map(|w| w.text)
            .collect();
        assert_eq!(cyrillic, ["Привет"]);
        assert_eq!(words("你好世界", &[], Script::Other), [] as [Word; 0]);
    }

    #[test]
    fn accented_letters_are_latin() {
        assert_eq!(latin("café naïve Größe"), ["café", "naïve", "Größe"]);
        // An accent typed after its letter stays with it.
        assert_eq!(latin("cafe\u{301} au lait"), ["cafe\u{301}", "au", "lait"]);
    }

    #[test]
    fn hidden_ranges_are_left_out_of_words() {
        let text = "Gl[G]ory to the [C]morning";
        let hidden = [2..5, 16..19];
        let found = words(text, &hidden, Script::Latin);
        let texts: Vec<_> = found.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["Glory", "to", "the", "morning"]);
        assert_eq!(&text[found[0].range.clone()], "Gl[G]ory");
        assert_eq!(&text[found[3].range.clone()], "morning");
    }

    #[test]
    fn a_line_of_only_hidden_text_has_no_words() {
        assert_eq!(
            words("[G] [D/F#] [Em]", &[0..3, 4..10, 11..15], Script::Latin),
            [] as [Word; 0]
        );
    }

    #[test]
    fn languages_have_scripts() {
        assert_eq!(Script::of_language("en-AU"), Script::Latin);
        assert_eq!(Script::of_language("ru"), Script::Cyrillic);
        assert_eq!(Script::of_language("el_GR"), Script::Greek);
        assert_eq!(Script::of_language("sr-Latn"), Script::Latin);
        assert_eq!(Script::of_language("ja"), Script::Other);
    }
}
