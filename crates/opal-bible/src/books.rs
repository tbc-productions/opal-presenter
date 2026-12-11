//! The books of the Bible: their ids in each format and their English names.
//!
//! Opal names books by their OSIS ids (`Gen`, `1Cor`). USFM/USX use three
//! letter codes (`GEN`, `1CO`) and Zefania numbers books from 1 (Genesis) to
//! 66 (Revelation). The 66 books of the Protestant canon are listed, in
//! order; other books (the deuterocanon) are kept by their own ids when a
//! file has them.

/// One book.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookInfo {
    /// The OSIS id, such as `Gen` or `1Cor`: Opal's name for the book.
    pub osis: &'static str,
    /// The USFM code, such as `GEN` or `1CO`.
    pub usfm: &'static str,
    /// The English name.
    pub name: &'static str,
    /// Other ways people write it, lower case, without full stops.
    pub abbreviations: &'static [&'static str],
}

macro_rules! books {
    ($( $osis:literal $usfm:literal $name:literal [$($abbr:literal),*] ),+ $(,)?) => {
        /// The 66 books, Genesis to Revelation. A book's Zefania number is
        /// its position here plus one.
        pub const BOOKS: &[BookInfo] = &[
            $(BookInfo { osis: $osis, usfm: $usfm, name: $name, abbreviations: &[$($abbr),*] }),+
        ];
    };
}

books! {
    "Gen" "GEN" "Genesis" ["gen", "ge", "gn"],
    "Exod" "EXO" "Exodus" ["exod", "exo", "ex"],
    "Lev" "LEV" "Leviticus" ["lev", "le", "lv"],
    "Num" "NUM" "Numbers" ["num", "nu", "nm", "nb"],
    "Deut" "DEU" "Deuteronomy" ["deut", "deu", "dt"],
    "Josh" "JOS" "Joshua" ["josh", "jos", "jsh"],
    "Judg" "JDG" "Judges" ["judg", "jdg", "jg", "jdgs"],
    "Ruth" "RUT" "Ruth" ["ruth", "rut", "ru", "rth"],
    "1Sam" "1SA" "1 Samuel" ["1sam", "1sa", "1 sam", "1 sa", "1s", "i samuel", "first samuel"],
    "2Sam" "2SA" "2 Samuel" ["2sam", "2sa", "2 sam", "2 sa", "2s", "ii samuel", "second samuel"],
    "1Kgs" "1KI" "1 Kings" ["1kgs", "1ki", "1 kgs", "1 ki", "1k", "i kings", "first kings"],
    "2Kgs" "2KI" "2 Kings" ["2kgs", "2ki", "2 kgs", "2 ki", "2k", "ii kings", "second kings"],
    "1Chr" "1CH" "1 Chronicles" ["1chr", "1ch", "1 chr", "1 ch", "1 chron", "i chronicles", "first chronicles"],
    "2Chr" "2CH" "2 Chronicles" ["2chr", "2ch", "2 chr", "2 ch", "2 chron", "ii chronicles", "second chronicles"],
    "Ezra" "EZR" "Ezra" ["ezra", "ezr"],
    "Neh" "NEH" "Nehemiah" ["neh", "ne"],
    "Esth" "EST" "Esther" ["esth", "est", "es"],
    "Job" "JOB" "Job" ["job", "jb"],
    "Ps" "PSA" "Psalms" ["ps", "psa", "psalm", "pss", "psm"],
    "Prov" "PRO" "Proverbs" ["prov", "pro", "prv", "pr"],
    "Eccl" "ECC" "Ecclesiastes" ["eccl", "ecc", "eccles", "ec", "qoh"],
    "Song" "SNG" "Song of Songs" ["song", "sng", "sos", "song of solomon", "canticles", "ss"],
    "Isa" "ISA" "Isaiah" ["isa", "is"],
    "Jer" "JER" "Jeremiah" ["jer", "je", "jr"],
    "Lam" "LAM" "Lamentations" ["lam", "la"],
    "Ezek" "EZK" "Ezekiel" ["ezek", "ezk", "eze"],
    "Dan" "DAN" "Daniel" ["dan", "da", "dn"],
    "Hos" "HOS" "Hosea" ["hos", "ho"],
    "Joel" "JOL" "Joel" ["joel", "jol", "jl"],
    "Amos" "AMO" "Amos" ["amos", "amo", "am"],
    "Obad" "OBA" "Obadiah" ["obad", "oba", "ob"],
    "Jonah" "JON" "Jonah" ["jonah", "jon", "jnh"],
    "Mic" "MIC" "Micah" ["mic", "mc"],
    "Nah" "NAM" "Nahum" ["nah", "nam", "na"],
    "Hab" "HAB" "Habakkuk" ["hab", "hb"],
    "Zeph" "ZEP" "Zephaniah" ["zeph", "zep", "zp"],
    "Hag" "HAG" "Haggai" ["hag", "hg"],
    "Zech" "ZEC" "Zechariah" ["zech", "zec", "zc"],
    "Mal" "MAL" "Malachi" ["mal", "ml"],
    "Matt" "MAT" "Matthew" ["matt", "mat", "mt"],
    "Mark" "MRK" "Mark" ["mark", "mrk", "mk", "mr"],
    "Luke" "LUK" "Luke" ["luke", "luk", "lk"],
    "John" "JHN" "John" ["john", "jhn", "jn", "joh"],
    "Acts" "ACT" "Acts" ["acts", "act", "ac"],
    "Rom" "ROM" "Romans" ["rom", "ro", "rm"],
    "1Cor" "1CO" "1 Corinthians" ["1cor", "1co", "1 cor", "1 co", "i corinthians", "first corinthians"],
    "2Cor" "2CO" "2 Corinthians" ["2cor", "2co", "2 cor", "2 co", "ii corinthians", "second corinthians"],
    "Gal" "GAL" "Galatians" ["gal", "ga"],
    "Eph" "EPH" "Ephesians" ["eph", "ephes"],
    "Phil" "PHP" "Philippians" ["phil", "php", "pp"],
    "Col" "COL" "Colossians" ["col", "co"],
    "1Thess" "1TH" "1 Thessalonians" ["1thess", "1th", "1 thess", "1 th", "i thessalonians", "first thessalonians"],
    "2Thess" "2TH" "2 Thessalonians" ["2thess", "2th", "2 thess", "2 th", "ii thessalonians", "second thessalonians"],
    "1Tim" "1TI" "1 Timothy" ["1tim", "1ti", "1 tim", "1 ti", "i timothy", "first timothy"],
    "2Tim" "2TI" "2 Timothy" ["2tim", "2ti", "2 tim", "2 ti", "ii timothy", "second timothy"],
    "Titus" "TIT" "Titus" ["titus", "tit"],
    "Phlm" "PHM" "Philemon" ["phlm", "phm", "philem"],
    "Heb" "HEB" "Hebrews" ["heb"],
    "Jas" "JAS" "James" ["jas", "jm"],
    "1Pet" "1PE" "1 Peter" ["1pet", "1pe", "1 pet", "1 pe", "1pt", "i peter", "first peter"],
    "2Pet" "2PE" "2 Peter" ["2pet", "2pe", "2 pet", "2 pe", "2pt", "ii peter", "second peter"],
    "1John" "1JN" "1 John" ["1john", "1jn", "1 jn", "1 jo", "i john", "first john"],
    "2John" "2JN" "2 John" ["2john", "2jn", "2 jn", "2 jo", "ii john", "second john"],
    "3John" "3JN" "3 John" ["3john", "3jn", "3 jn", "3 jo", "iii john", "third john"],
    "Jude" "JUD" "Jude" ["jude", "jud"],
    "Rev" "REV" "Revelation" ["rev", "re", "rv", "revelations", "apocalypse"],
}

/// The book with OSIS id `osis`.
#[must_use]
pub fn by_osis(osis: &str) -> Option<&'static BookInfo> {
    BOOKS
        .iter()
        .find(|book| book.osis.eq_ignore_ascii_case(osis))
}

/// The book with USFM code `usfm`.
#[must_use]
pub fn by_usfm(usfm: &str) -> Option<&'static BookInfo> {
    BOOKS
        .iter()
        .find(|book| book.usfm.eq_ignore_ascii_case(usfm))
}

/// The book with Zefania number `number` (1 is Genesis).
#[must_use]
pub fn by_number(number: usize) -> Option<&'static BookInfo> {
    number.checked_sub(1).and_then(|at| BOOKS.get(at))
}

/// Folds a book name for matching: lower case, full stops and extra spaces
/// dropped, and a number joined to the name it starts (`1 Cor.` → `1 cor`).
#[must_use]
pub fn fold(name: &str) -> String {
    name.replace('.', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The book `name` means: an exact name, OSIS id, USFM code or abbreviation,
/// or else the only book whose name starts with it (`Phili` is Philippians,
/// but `Ph` could be Philippians or Philemon). Ignores case and full stops.
#[must_use]
pub fn find(name: &str) -> Option<&'static BookInfo> {
    let folded = fold(name);
    if folded.is_empty() {
        return None;
    }
    let joined = folded.replace(' ', "");
    let exact = BOOKS.iter().find(|book| {
        fold(book.name) == folded
            || book.osis.eq_ignore_ascii_case(&joined)
            || book.usfm.eq_ignore_ascii_case(&joined)
            || book
                .abbreviations
                .iter()
                .any(|abbr| *abbr == folded || abbr.replace(' ', "") == joined)
    });
    if exact.is_some() {
        return exact;
    }
    let mut starting = BOOKS.iter().filter(|book| {
        let name = fold(book.name);
        name.starts_with(&folded) || name.replace(' ', "").starts_with(&joined)
    });
    match (starting.next(), starting.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_66_books_with_unique_ids() {
        assert_eq!(BOOKS.len(), 66);
        for (i, a) in BOOKS.iter().enumerate() {
            for b in &BOOKS[i + 1..] {
                assert_ne!(a.osis, b.osis);
                assert_ne!(a.usfm, b.usfm);
            }
        }
        assert_eq!(by_number(1).unwrap().osis, "Gen");
        assert_eq!(by_number(40).unwrap().osis, "Matt");
        assert_eq!(by_number(66).unwrap().osis, "Rev");
        assert_eq!(by_usfm("1co").unwrap().osis, "1Cor");
    }

    #[test]
    fn finds_books_however_they_are_written() {
        let osis = |name: &str| find(name).map(|book| book.osis);
        assert_eq!(osis("John"), Some("John"));
        assert_eq!(osis("jn"), Some("John"));
        assert_eq!(osis("1 John"), Some("1John"));
        assert_eq!(osis("1Jn"), Some("1John"));
        assert_eq!(osis("1 Cor."), Some("1Cor"));
        assert_eq!(osis("First Corinthians"), Some("1Cor"));
        assert_eq!(osis("Psalm"), Some("Ps"));
        assert_eq!(osis("Song of Solomon"), Some("Song"));
        assert_eq!(osis("Phili"), Some("Phil"));
        assert_eq!(osis("Rev"), Some("Rev"));
        // Too short to tell apart.
        assert_eq!(osis("Ph"), None);
        assert_eq!(osis("Nothing"), None);
    }
}
