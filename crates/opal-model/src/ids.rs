//! Identifiers and the small string types items are made of.
//!
//! Loading is lenient: string values with a syntax of their own (language
//! tags, timestamps, metadata keys, section ids, asset references) are kept
//! exactly as written and checked by [`crate::validate`], so one bad value
//! never stops a file from opening. Item ids are the exception: an item
//! without a readable id cannot take part in a library, so a bad id is a load
//! error.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The stable identity of a library item: a UUID, written in lowercase with
/// hyphens. New items get a version 7 UUID ([`ItemId::generate`]); ids of other
/// versions (from older tools) are accepted.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(uuid::Uuid);

/// Styles are library items, so a style is referred to by its item id.
pub type StyleId = ItemId;

impl ItemId {
    /// A new version 7 UUID from the current time and random bits.
    #[must_use]
    pub fn generate() -> Self {
        Self(uuid::Uuid::now_v7())
    }

    /// Wraps an existing UUID.
    #[must_use]
    pub const fn from_uuid(uuid: uuid::Uuid) -> Self {
        Self(uuid)
    }

    /// The UUID.
    #[must_use]
    pub const fn as_uuid(&self) -> &uuid::Uuid {
        &self.0
    }

    /// Reads an id. Accepts any form the `uuid` crate does (upper case,
    /// braces, no hyphens); [`Display`](fmt::Display) gives the canonical
    /// lowercase hyphenated form.
    pub fn parse(text: &str) -> Result<Self, InvalidItemId> {
        uuid::Uuid::parse_str(text)
            .map(Self)
            .map_err(|_| InvalidItemId(text.to_owned()))
    }
}

impl fmt::Display for ItemId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0.hyphenated(), f)
    }
}

impl fmt::Debug for ItemId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ItemId({self})")
    }
}

impl FromStr for ItemId {
    type Err = InvalidItemId;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for ItemId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ItemId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// Text that is not a UUID was given as an item id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not an item id (a UUID such as 0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10)")]
pub struct InvalidItemId(pub String);

macro_rules! string_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            /// Wraps text as it is. Use [`crate::validate`] to check it.
            #[must_use]
            pub fn new(text: impl Into<String>) -> Self {
                Self(text.into())
            }

            /// The text as written.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({:?})", stringify!($name), self.0)
            }
        }

        impl From<&str> for $name {
            fn from(text: &str) -> Self {
                Self(text.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(text: String) -> Self {
                Self(text)
            }
        }

        impl std::borrow::Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }
    };
}

string_type! {
    /// A section's id, unique within its song or slides item: letters,
    /// digits, `-` and `_` (`v1`, `chorus`, `pre-chorus-2`).
    SectionId
}

string_type! {
    /// A variation's id, unique within its item, with the same characters as
    /// a [`SectionId`].
    VariationId
}

string_type! {
    /// A BCP 47 language tag such as `en`, `es` or `zh-Hant`. Tags compare
    /// case-insensitively when lyrics are resolved
    /// ([`LanguageTag::matches`]).
    LanguageTag
}

string_type! {
    /// An RFC 3339 timestamp with a UTC offset, kept exactly as written
    /// (`2026-11-29T10:00:00+11:00`).
    Timestamp
}

string_type! {
    /// A namespaced custom metadata key: `opal:…` for Opal's own, a
    /// reverse-DNS prefix such as `org.mychurch:campus` for everyone else.
    MetadataKey
}

string_type! {
    /// A reference to a file in the library, by its contents: `blake3:`
    /// followed by the 64 lowercase hex digits of its hash. The item's
    /// `assets` says where the file is.
    AssetRef
}

impl LanguageTag {
    /// Whether two tags name the same language, ignoring case (`en-AU` and
    /// `en-au`).
    #[must_use]
    pub fn matches(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }

    /// Whether this is a well-formed tag: a two- or three-letter language,
    /// then subtags of two to eight letters or digits, separated by `-`.
    /// After a one-letter subtag (`x` for a language of the library's
    /// own, as in `en-x-kriol`) the subtags may be one to eight long.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let mut parts = self.0.split('-');
        let Some(language) = parts.next() else {
            return false;
        };
        if !(2..=3).contains(&language.len()) || !language.bytes().all(|b| b.is_ascii_alphabetic())
        {
            return false;
        }
        let mut extended = false;
        let mut owes_one = false;
        for part in parts {
            if !part.bytes().all(|b| b.is_ascii_alphanumeric()) || part.len() > 8 {
                return false;
            }
            if part.len() == 1 && !extended {
                // A singleton: at least one subtag must follow it.
                extended = true;
                owes_one = true;
            } else if part.len() == 1 || extended {
                owes_one = false;
            } else if part.len() < 2 {
                return false;
            }
        }
        !owes_one
    }

    /// Whether this is a language of the library's own, such as
    /// `en-x-kriol` (spelt as English) or `und-x-kriol`.
    #[must_use]
    pub fn is_private(&self) -> bool {
        self.0.to_ascii_lowercase().contains("-x-")
    }
}

impl SectionId {
    /// Whether the id uses only the allowed characters and is not empty.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        is_simple_id(&self.0)
    }
}

impl VariationId {
    /// Whether the id uses only the allowed characters and is not empty.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        is_simple_id(&self.0)
    }
}

pub(crate) fn is_simple_id(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl MetadataKey {
    /// The part before the `:`, such as `org.mychurch`.
    #[must_use]
    pub fn namespace(&self) -> Option<&str> {
        self.0.split_once(':').map(|(namespace, _)| namespace)
    }

    /// Whether the key is `namespace:name`, where the namespace is lowercase
    /// letters and digits in parts joined by `.` or `-`, and the name is
    /// letters, digits, `_`, `.` or `-`.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let Some((namespace, name)) = self.0.split_once(':') else {
            return false;
        };
        let namespace_ok = namespace.split(['.', '-']).all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        });
        let name_ok = !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
        namespace_ok && name_ok
    }
}

impl AssetRef {
    /// A reference to the asset with this BLAKE3 hash (64 hex digits).
    #[must_use]
    pub fn blake3(hex: &str) -> Self {
        Self(format!("blake3:{}", hex.to_ascii_lowercase()))
    }

    /// The hash's hex digits, if this is a well-formed reference.
    #[must_use]
    pub fn hash(&self) -> Option<&str> {
        let hex = self.0.strip_prefix("blake3:")?;
        (hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
            .then_some(hex)
    }

    /// Whether this is `blake3:` and 64 lowercase hex digits.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.hash().is_some()
    }
}

impl Timestamp {
    /// Whether this is an RFC 3339 date and time with an offset:
    /// `YYYY-MM-DDTHH:MM:SS`, optional fractional seconds, then `Z` or
    /// `±HH:MM`. The day is checked against the month (and leap years).
    #[must_use]
    pub fn is_valid(&self) -> bool {
        is_rfc3339(self.0.as_bytes())
    }
}

fn digits(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(bytes.iter().fold(0, |n, b| n * 10 + u32::from(b - b'0')))
}

fn is_rfc3339(s: &[u8]) -> bool {
    if s.len() < 20 {
        return false;
    }
    let (Some(year), Some(month), Some(day)) =
        (digits(&s[0..4]), digits(&s[5..7]), digits(&s[8..10]))
    else {
        return false;
    };
    if s[4] != b'-' || s[7] != b'-' || !matches!(s[10], b'T' | b't' | b' ') {
        return false;
    }
    let (Some(hour), Some(minute), Some(second)) =
        (digits(&s[11..13]), digits(&s[14..16]), digits(&s[17..19]))
    else {
        return false;
    };
    if s[13] != b':' || s[16] != b':' {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    // A leap second (60) is allowed by RFC 3339.
    if day == 0 || day > days_in_month || hour > 23 || minute > 59 || second > 60 {
        return false;
    }
    let mut rest = &s[19..];
    if let Some(fraction) = rest.strip_prefix(b".") {
        let count = fraction.iter().take_while(|b| b.is_ascii_digit()).count();
        if count == 0 {
            return false;
        }
        rest = &fraction[count..];
    }
    match rest {
        [b'Z' | b'z'] => true,
        [b'+' | b'-', h1, h2, b':', m1, m2] => {
            matches!((digits(&[*h1, *h2]), digits(&[*m1, *m2])), (Some(h), Some(m)) if h <= 23 && m <= 59)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_ids_read_any_form_and_write_lowercase() {
        let id = ItemId::parse("0193B6C2-6D1E-7C55-9A0E-2F4D9C1B7A10").unwrap();
        assert_eq!(id.to_string(), "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10");
        assert!(ItemId::parse("nope").is_err());
        assert_eq!(ItemId::generate().as_uuid().get_version_num(), 7);
    }

    #[test]
    fn language_tags() {
        for good in [
            "en",
            "es",
            "zh-Hant",
            "en-AU",
            "haw",
            "sr-Latn-RS",
            "en-x-kriol",
            "und-x-torres-strait",
        ] {
            assert!(LanguageTag::from(good).is_valid(), "{good}");
        }
        for bad in [
            "",
            "e",
            "english",
            "en_AU",
            "en-",
            "en-a",
            "en-x",
            "und-x-toolongname",
        ] {
            assert!(!LanguageTag::from(bad).is_valid(), "{bad}");
        }
        assert!(LanguageTag::from("en-AU").matches(&"en-au".into()));
    }

    #[test]
    fn metadata_keys() {
        for good in ["opal:favourite", "org.mychurch:campus", "au-org.x:a_b.c-d"] {
            assert!(MetadataKey::from(good).is_valid(), "{good}");
        }
        for bad in [
            "campus",
            ":campus",
            "Org.x:campus",
            "org..x:a",
            "org.x:",
            "org.x:a b",
        ] {
            assert!(!MetadataKey::from(bad).is_valid(), "{bad}");
        }
    }

    #[test]
    fn timestamps() {
        for good in [
            "2026-11-29T10:00:00+11:00",
            "2026-11-29T00:00:00Z",
            "2024-02-29T23:59:60.123-05:30",
        ] {
            assert!(Timestamp::from(good).is_valid(), "{good}");
        }
        for bad in [
            "2026-11-29",
            "2026-11-29T10:00:00",
            "2025-02-29T10:00:00Z",
            "2026-13-01T10:00:00Z",
            "2026-11-29T24:00:00Z",
            "2026-11-29T10:00:00.Z",
            "2026-11-29T10:00:00+1100",
        ] {
            assert!(!Timestamp::from(bad).is_valid(), "{bad}");
        }
    }

    #[test]
    fn asset_refs() {
        let hex = "a".repeat(64);
        assert_eq!(
            AssetRef::blake3(&hex.to_uppercase()).hash(),
            Some(hex.as_str())
        );
        assert!(!AssetRef::from("blake3:abc").is_valid());
        assert!(!AssetRef::from(format!("sha256:{hex}")).is_valid());
    }
}
