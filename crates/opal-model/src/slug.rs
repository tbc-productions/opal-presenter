//! Readable file names from titles.
//!
//! A slug is lowercase, with accents removed from Latin letters
//! (`Sublime Gracia del Señor` → `sublime-gracia-del-senor`), letters from
//! other scripts kept, and every run of anything else turned into one `-`.
//! It is at most [`MAX_SLUG_LEN`] bytes, cut at a word boundary where
//! possible. A title with nothing usable gives `untitled`, and names
//! Windows reserves (`con`, `nul`, `com1`, …) get `-item` added.
//!
//! File names are only for people browsing the folder: identity is the id
//! inside the file, so a slug never needs to be stable or unique on its own.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The longest slug, in bytes, leaving room for `-2` and an extension
/// within every platform's file-name limit.
pub const MAX_SLUG_LEN: usize = 80;

/// A slug for `title`.
#[must_use]
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in title.nfkd().filter(|c| !is_combining_mark(*c)) {
        let folded: &str = match c {
            'ß' => "ss",
            'æ' | 'Æ' => "ae",
            'œ' | 'Œ' => "oe",
            'ø' | 'Ø' => "o",
            'đ' | 'Đ' | 'ð' | 'Ð' => "d",
            'ł' | 'Ł' => "l",
            'þ' | 'Þ' => "th",
            'ı' => "i",
            '\'' | '’' | 'ʼ' => continue,
            _ => "",
        };
        if !folded.is_empty() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push_str(folded);
        } else if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.extend(c.to_lowercase());
        } else {
            gap = true;
        }
    }
    // Recompose what is left (other scripts) so names are NFC.
    let mut out: String = out.nfc().collect();
    if out.len() > MAX_SLUG_LEN {
        let mut cut = MAX_SLUG_LEN;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(match out[..cut].rfind('-') {
            Some(dash) if dash >= MAX_SLUG_LEN / 2 => dash,
            _ => cut,
        });
        while out.ends_with('-') {
            out.pop();
        }
    }
    if out.is_empty() {
        return "untitled".into();
    }
    if is_reserved(&out) {
        out.push_str("-item");
    }
    out
}

/// A slug for `title` that `taken` says is free: the plain slug, or the slug
/// with `-2`, `-3` and so on added.
#[must_use]
pub fn unique_slug(title: &str, mut taken: impl FnMut(&str) -> bool) -> String {
    let base = slug(title);
    if !taken(&base) {
        return base;
    }
    let mut n = 2_u64;
    loop {
        let candidate = format!("{base}-{n}");
        if !taken(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// The longest folder name, in bytes.
pub const MAX_FOLDER_NAME_LEN: usize = 80;

/// A folder name as it is kept (spaces at the ends removed), or `None` if
/// it cannot be one: empty, hidden (starting with `.`), ending with `.`,
/// too long, a name Windows reserves (`con`, `com1`…), or with characters
/// some systems do not allow in names (`/ \\ : * ? " < > |`).
#[must_use]
pub fn folder_name(name: &str) -> Option<String> {
    let trimmed = name.trim();
    let bad = trimmed.is_empty()
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed.len() > MAX_FOLDER_NAME_LEN
        || is_reserved(&trimmed.to_ascii_lowercase())
        || trimmed.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        });
    (!bad).then(|| trimmed.to_owned())
}

/// A folder path (names with `/` between) as it is kept, each name checked
/// by [`folder_name`]; empty for none.
#[must_use]
pub fn folder_path(path: &str) -> Option<String> {
    let path = path.trim().trim_matches('/');
    if path.is_empty() {
        return Some(String::new());
    }
    let names: Option<Vec<String>> = path.split('/').map(folder_name).collect();
    Some(names?.join("/"))
}

fn is_reserved(name: &str) -> bool {
    matches!(name, "con" | "prn" | "aux" | "nul")
        || (name.len() == 4
            && (name.starts_with("com") || name.starts_with("lpt"))
            && name.as_bytes()[3].is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Amazing Grace"), "amazing-grace");
        assert_eq!(
            slug("Amazing Grace (My Chains Are Gone)"),
            "amazing-grace-my-chains-are-gone"
        );
        assert_eq!(slug("Sublime Gracia del Señor"), "sublime-gracia-del-senor");
        assert_eq!(slug("’Twas grace that taught"), "twas-grace-that-taught");
        assert_eq!(
            slug("Großer Gott, wir loben dich"),
            "grosser-gott-wir-loben-dich"
        );
        assert_eq!(slug("Ærø  —  Øst"), "aero-ost");
        assert_eq!(
            slug("주 하나님 지으신 모든 세계"),
            "주-하나님-지으신-모든-세계"
        );
        assert_eq!(slug("  ...  "), "untitled");
        assert_eq!(slug(""), "untitled");
        assert_eq!(slug("CON"), "con-item");
        assert_eq!(slug("com1"), "com1-item");
        assert_eq!(slug("Com1 Song"), "com1-song");
        assert_eq!(slug("ﬁve ½"), "five-1-2");
    }

    #[test]
    fn folder_names_are_checked() {
        assert_eq!(folder_name("  Christmas ").as_deref(), Some("Christmas"));
        for bad in [
            "",
            "  ",
            ".hidden",
            "a/b",
            "a:b",
            "con",
            "COM1",
            "dots.",
            "tab\there",
        ] {
            assert!(folder_name(bad).is_none(), "{bad:?}");
        }
        assert_eq!(
            folder_path("/Backgrounds/ Easter /").as_deref(),
            Some("Backgrounds/Easter")
        );
        assert_eq!(folder_path("").as_deref(), Some(""));
        assert_eq!(folder_path("a//b"), None);
    }

    #[test]
    fn long_titles_are_cut_at_a_word() {
        let title = "word ".repeat(40);
        let s = slug(&title);
        assert!(s.len() <= MAX_SLUG_LEN);
        assert!(s.ends_with("word"));
        let one = "a".repeat(200);
        assert_eq!(slug(&one).len(), MAX_SLUG_LEN);
        let wide = "한".repeat(100);
        assert!(slug(&wide).len() <= MAX_SLUG_LEN);
    }

    #[test]
    fn unique_slugs() {
        let taken = ["amazing-grace", "amazing-grace-2"];
        assert_eq!(
            unique_slug("Amazing Grace", |s| taken.contains(&s)),
            "amazing-grace-3"
        );
        assert_eq!(unique_slug("Other", |s| taken.contains(&s)), "other");
    }
}
