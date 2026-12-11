//! Well-known English translations, for suggesting a proper name when a
//! file gives only a code such as `ENGLISHNLT`.

/// Short names and full names, longest short name first so `NKJV` is
/// found before `KJV`.
const KNOWN: &[(&str, &str)] = &[
    ("NASB", "New American Standard Bible"),
    ("NIRV", "New International Reader’s Version"),
    ("NKJV", "New King James Version"),
    ("NRSV", "New Revised Standard Version"),
    ("AMP", "Amplified Bible"),
    ("ASV", "American Standard Version"),
    ("BSB", "Berean Standard Bible"),
    ("CEB", "Common English Bible"),
    ("CEV", "Contemporary English Version"),
    ("CSB", "Christian Standard Bible"),
    ("ESV", "English Standard Version"),
    ("GNT", "Good News Translation"),
    ("KJV", "King James Version"),
    ("LSB", "Legacy Standard Bible"),
    ("MSG", "The Message"),
    ("NCV", "New Century Version"),
    ("NET", "New English Translation"),
    ("NIV", "New International Version"),
    ("NLT", "New Living Translation"),
    ("RSV", "Revised Standard Version"),
    ("TPT", "The Passion Translation"),
    ("WEB", "World English Bible"),
];

/// The short and full name of the well-known translation a code names,
/// such as `ENGLISHNLT` or `nlt`. Only a code (one word, no spaces) is
/// looked at; a proper name is left as it is.
#[must_use]
pub fn suggest(code: &str) -> Option<(&'static str, &'static str)> {
    let code = code.trim();
    if code.is_empty() || code.contains(char::is_whitespace) {
        return None;
    }
    let upper = code.to_ascii_uppercase();
    let word = upper
        .strip_prefix("ENGLISH")
        .or_else(|| upper.strip_prefix("ENG"))
        .or_else(|| upper.strip_prefix("EN"))
        .unwrap_or(&upper)
        .trim_matches(|c: char| !c.is_ascii_alphanumeric());
    KNOWN
        .iter()
        .find(|(short, _)| word == *short || upper.ends_with(short))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::suggest;

    #[test]
    fn codes_become_names() {
        assert_eq!(
            suggest("ENGLISHNLT"),
            Some(("NLT", "New Living Translation"))
        );
        assert_eq!(suggest("nkjv"), Some(("NKJV", "New King James Version")));
        assert_eq!(suggest("eng-KJV"), Some(("KJV", "King James Version")));
    }

    #[test]
    fn names_and_unknown_codes_are_left() {
        assert_eq!(suggest("New Living Translation"), None);
        assert_eq!(suggest("SAMPLE"), None);
        assert_eq!(suggest(""), None);
    }
}
