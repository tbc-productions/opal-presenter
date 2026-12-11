//! Plugin versions (`1.2.0`) and the ranges of Opal versions a plugin was
//! made for (`>=0.2, <2`). A pre-release such as `0.1.0-alpha.7` counts as
//! its release, `0.1.0`, so plugins can be tried on test builds.

use std::cmp::Ordering;

/// A version: major, minor and patch.
pub type Version = (u64, u64, u64);

/// Reads `1`, `1.2` or `1.2.3`, with any pre-release or build part after
/// `-` or `+` ignored.
#[must_use]
pub fn parse(text: &str) -> Option<Version> {
    let text = text.trim();
    let core = text.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let mut next = || -> Option<u64> {
        match parts.next() {
            None => Some(0),
            Some(part) if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) => {
                part.parse().ok()
            }
            Some(_) => None,
        }
    };
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

/// Compares two version texts; an unreadable one sorts first.
#[must_use]
pub fn compare(a: &str, b: &str) -> Ordering {
    parse(a).cmp(&parse(b))
}

/// A range: comparisons joined by commas, all of which must hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range(Vec<(Ordering, bool, Version)>);

impl Range {
    /// Reads `>=0.2, <2`. Each part is `>=`, `>`, `<=`, `<` or `=` (or no
    /// operator, meaning `=`) and a version.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = Vec::new();
        for part in text.split(',') {
            let part = part.trim();
            let (ordering, or_equal, rest) = if let Some(rest) = part.strip_prefix(">=") {
                (Ordering::Greater, true, rest)
            } else if let Some(rest) = part.strip_prefix("<=") {
                (Ordering::Less, true, rest)
            } else if let Some(rest) = part.strip_prefix('>') {
                (Ordering::Greater, false, rest)
            } else if let Some(rest) = part.strip_prefix('<') {
                (Ordering::Less, false, rest)
            } else {
                (
                    Ordering::Equal,
                    true,
                    part.strip_prefix('=').unwrap_or(part),
                )
            };
            parts.push((ordering, or_equal, parse(rest)?));
        }
        (!parts.is_empty()).then_some(Self(parts))
    }

    /// Whether `version` is in the range.
    #[must_use]
    pub fn contains(&self, version: Version) -> bool {
        self.0.iter().all(|&(wanted, or_equal, bound)| {
            let found = version.cmp(&bound);
            found == wanted || (or_equal && found == Ordering::Equal)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read() {
        assert_eq!(parse("1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse("2"), Some((2, 0, 0)));
        assert_eq!(parse("0.1.0-alpha.7"), Some((0, 1, 0)));
        assert_eq!(parse("1.x"), None);
        assert_eq!(parse("1.2.3.4"), None);
        assert_eq!(compare("1.10.0", "1.9.9"), Ordering::Greater);
    }

    #[test]
    fn ranges_hold() {
        let range = Range::parse(">=0.1, <2").unwrap();
        assert!(range.contains((0, 1, 0)));
        assert!(range.contains((1, 9, 9)));
        assert!(!range.contains((2, 0, 0)));
        assert!(!range.contains((0, 0, 9)));
        assert!(Range::parse("=1.2").unwrap().contains((1, 2, 0)));
        assert!(Range::parse(">=x").is_none());
    }
}
