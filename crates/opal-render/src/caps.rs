//! All caps and small caps.
//!
//! - **All caps** changes the text itself to capitals, using the block's
//!   language for the few languages whose capitals differ from Unicode's
//!   defaults: Turkish and Azerbaijani keep the dot on a capital İ, and Greek
//!   drops accents from capitals (as Greek typesetting does). Everything else
//!   uses Unicode's own mapping, so ß becomes SS.
//! - **Small caps** uses the font's own small capitals (the OpenType `smcp`
//!   feature, and `c2sc` to turn capitals into small capitals too) when the
//!   font has them. When it does not, they are made from capitals drawn
//!   smaller ([`SYNTHETIC_SMALL_CAPS`] of the size).

/// How a span's letters are cased.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Caps {
    /// As written.
    #[default]
    Normal,
    /// Every letter a capital.
    All,
    /// Lower-case letters as small capitals; capitals stay full size.
    Small,
    /// Every letter a small capital.
    AllSmall,
}

/// The size of made-up small capitals, relative to the text, when the font
/// has no small capitals of its own.
pub const SYNTHETIC_SMALL_CAPS: f32 = 0.72;

/// The primary language subtag of a BCP 47 tag, lower case.
fn language(tag: Option<&str>) -> String {
    tag.and_then(|tag| tag.split(['-', '_']).next())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// `c` in capitals, for text in `language`.
fn upper_char(c: char, lang: &str, out: &mut String) {
    match lang {
        "tr" | "az" if c == 'i' => out.push('İ'),
        "el" => {
            let plain = match c {
                'ά' | 'Ά' => Some('Α'),
                'έ' | 'Έ' => Some('Ε'),
                'ή' | 'Ή' => Some('Η'),
                'ί' | 'Ί' => Some('Ι'),
                'ό' | 'Ό' => Some('Ο'),
                'ύ' | 'Ύ' => Some('Υ'),
                'ώ' | 'Ώ' => Some('Ω'),
                'ΐ' | 'ϊ' => Some('Ϊ'),
                'ΰ' | 'ϋ' => Some('Ϋ'),
                _ => None,
            };
            match plain {
                Some(p) => out.push(p),
                None => out.extend(c.to_uppercase()),
            }
        }
        _ => out.extend(c.to_uppercase()),
    }
}

/// `text` in capitals, for text in `language` (a BCP 47 tag such as `tr`
/// or `el-GR`; `None` uses Unicode's defaults).
#[must_use]
pub fn uppercase(text: &str, language_tag: Option<&str>) -> String {
    let lang = language(language_tag);
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        upper_char(c, &lang, &mut out);
    }
    out
}

/// A span's text as drawn, with the byte ranges (in the new text) to draw
/// smaller as made-up small capitals.
pub(crate) struct Cased {
    pub(crate) text: String,
    pub(crate) small: Vec<std::ops::Range<usize>>,
}

/// Cases `text` for drawing. `synthesise` makes small capitals from
/// capitals (when the font has none of its own).
pub(crate) fn case(text: &str, caps: Caps, language_tag: Option<&str>, synthesise: bool) -> Cased {
    match caps {
        Caps::Normal => Cased {
            text: text.to_owned(),
            small: Vec::new(),
        },
        Caps::All => Cased {
            text: uppercase(text, language_tag),
            small: Vec::new(),
        },
        Caps::Small | Caps::AllSmall if !synthesise => Cased {
            text: text.to_owned(),
            small: Vec::new(),
        },
        Caps::Small | Caps::AllSmall => {
            let lang = language(language_tag);
            let mut out = String::with_capacity(text.len());
            let mut small: Vec<std::ops::Range<usize>> = Vec::new();
            for c in text.chars() {
                let start = out.len();
                let shrink = if caps == Caps::AllSmall {
                    c.is_alphabetic()
                } else {
                    c.is_lowercase()
                };
                upper_char(c, &lang, &mut out);
                if shrink {
                    match small.last_mut() {
                        Some(last) if last.end == start => last.end = out.len(),
                        _ => small.push(start..out.len()),
                    }
                }
            }
            Cased { text: out, small }
        }
    }
}

/// Where byte `at` of `text` lands once the text is cased: the length of
/// the cased text before it. Casing works a character at a time, so this
/// keeps chords over the letters they belong to.
pub(crate) fn cased_offset(
    text: &str,
    at: usize,
    caps: Caps,
    language_tag: Option<&str>,
    synthesise: bool,
) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    case(&text[..at], caps, language_tag, synthesise).text.len()
}

/// True if the font in `data` (face `index` of a collection) has the
/// OpenType substitution feature `tag`, such as `smcp`. Reads the font's
/// GSUB feature list; anything unreadable counts as not having it.
#[must_use]
pub fn has_feature(data: &[u8], index: u32, tag: [u8; 4]) -> bool {
    let u16_at = |at: usize| -> Option<usize> {
        data.get(at..at + 2)
            .map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])))
    };
    let u32_at = |at: usize| -> Option<usize> {
        data.get(at..at + 4)
            .and_then(|b| usize::try_from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok())
    };
    let find = || -> Option<bool> {
        let mut face = 0;
        if data.get(0..4)? == b"ttcf" {
            let count = u32_at(8)?;
            let index = usize::try_from(index).ok()?;
            if index >= count {
                return None;
            }
            face = u32_at(12 + 4 * index)?;
        }
        let tables = u16_at(face + 4)?;
        let gsub = (0..tables)
            .map(|i| face + 12 + 16 * i)
            .find(|record| data.get(*record..*record + 4) == Some(b"GSUB".as_slice()))
            .and_then(|record| u32_at(record + 8))?;
        let list = gsub + u16_at(gsub + 6)?;
        let features = u16_at(list)?;
        Some((0..features).any(|i| {
            let at = list + 2 + 6 * i;
            data.get(at..at + 4) == Some(tag.as_slice())
        }))
    };
    find().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uppercase_follows_the_language() {
        assert_eq!(uppercase("istanbul", None), "ISTANBUL");
        assert_eq!(uppercase("istanbul", Some("tr")), "İSTANBUL");
        assert_eq!(uppercase("ırmak", Some("tr-TR")), "IRMAK");
        assert_eq!(uppercase("bakı", Some("az")), "BAKI");
        assert_eq!(uppercase("Καλημέρα", Some("el")), "ΚΑΛΗΜΕΡΑ");
        assert_eq!(uppercase("Καλημέρα", None), "ΚΑΛΗΜΈΡΑ");
        assert_eq!(uppercase("Straße", Some("de")), "STRASSE");
    }

    #[test]
    fn synthetic_small_caps_mark_the_letters_to_shrink() {
        let cased = case("Holy ßpirit", Caps::Small, None, true);
        assert_eq!(cased.text, "HOLY SSPIRIT");
        // "OLY" and "SSPIRIT" (ß became two letters).
        assert_eq!(cased.small, [1..4, 5..12]);
        let all = case("Holy", Caps::AllSmall, None, true);
        assert_eq!(all.small.len(), 1);
        assert_eq!(all.small[0], 0..4);
        // With real small caps the text is left for the font.
        assert_eq!(case("Holy", Caps::Small, None, false).text, "Holy");
    }

    #[test]
    fn chord_offsets_follow_casing() {
        // A chord before "e" in "Straße eins": after "Straße " (8 bytes),
        // which becomes "STRASSE " (8 bytes too: ß is 2 bytes, SS is 2).
        assert_eq!(cased_offset("Straße eins", 8, Caps::All, None, false), 8);
        // Turkish i is 1 byte; İ is 2.
        assert_eq!(cased_offset("iki", 1, Caps::All, Some("tr"), false), 2);
    }

    #[test]
    fn feature_lookup_reads_gsub() {
        let noto: &[u8] = include_bytes!("../fonts/NotoSans-Regular.ttf");
        let tuffy: &[u8] = include_bytes!("../tests/fonts/Tuffy.ttf");
        assert!(has_feature(noto, 0, *b"smcp"), "Noto Sans has small caps");
        assert!(!has_feature(tuffy, 0, *b"smcp"), "Tuffy has none");
        assert!(!has_feature(b"not a font", 0, *b"smcp"));
    }
}
