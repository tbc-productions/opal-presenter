//! The public-domain Bibles that ship with Opal (see `bundled/NOTICE`): the
//! World English Bible (British spelling), the King James Version and the
//! Berean Standard Bible, in Opal's Bible format.

/// Each bundled Bible's file name, abbreviation and full name, in
/// alphabetical order of abbreviation, for showing them before they are
/// read (a test checks they match the files).
pub const LISTED: [(&str, &str, &str); 3] = [
    ("bsb", "BSB", "Berean Standard Bible"),
    ("kjv", "KJV", "King James Version (1769)"),
    ("web", "WEB", "World English Bible (Updated, British)"),
];

/// Each bundled Bible: a file name to save it as, and its bytes.
pub const BUNDLED: [(&str, &[u8]); 3] = [
    ("web", include_bytes!("../bundled/web.opal-bible")),
    ("kjv", include_bytes!("../bundled/kjv.opal-bible")),
    ("bsb", include_bytes!("../bundled/bsb.opal-bible")),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bible;

    #[test]
    fn every_bundled_bible_reads_whole() {
        for (name, bytes) in BUNDLED {
            let bible = Bible::read(std::io::Cursor::new(bytes)).unwrap();
            assert_eq!(bible.books.len(), 66, "{name}");
            assert!(!bible.info.abbreviation.is_empty(), "{name}");
            assert!(bible.info.copyright.is_some(), "{name}");
            assert!(bible.info.paragraphs, "{name} keeps its paragraphs");
            assert!(bible.info.words_of_jesus, "{name} keeps the words of Jesus");
            assert!(bible.info.notes, "{name} keeps its footnotes");
        }
    }

    #[test]
    fn the_listed_names_match_the_files() {
        for (file, abbreviation, name) in LISTED {
            let (_, bytes) = BUNDLED.iter().find(|(n, _)| *n == file).unwrap();
            let bible = Bible::read(std::io::Cursor::new(bytes)).unwrap();
            assert_eq!(bible.info.abbreviation, abbreviation, "{file}");
            assert_eq!(bible.info.name, name, "{file}");
        }
        assert_eq!(LISTED.len(), BUNDLED.len());
    }

    #[test]
    fn the_bsb_keeps_the_greatest_commandment_as_the_sample_shows_it() {
        let (_, bytes) = BUNDLED.iter().find(|(n, _)| *n == "bsb").unwrap();
        let bible = Bible::read(std::io::Cursor::new(bytes)).unwrap();
        let passage = crate::parse("Mark 12:28-31").unwrap();
        let verses = bible.verses(&passage[0]);
        assert_eq!(verses[0].headings[0].text, "The Greatest Commandment");
        assert_eq!(verses[0].wj, []);
        assert_eq!(&verses[1].text[..verses[1].wj[0].start], "Jesus replied, ");
        assert_eq!(verses[2].notes[0].text, "Deuteronomy 6:4–5");
        assert_eq!(verses[3].notes[0].text, "Leviticus 19:18");
    }

    #[test]
    fn the_web_keeps_its_poetry() {
        let (_, bytes) = BUNDLED.iter().find(|(n, _)| *n == "web").unwrap();
        let bible = Bible::read(std::io::Cursor::new(bytes)).unwrap();
        let psalm = crate::parse("Ps 23:1").unwrap();
        let lines: Vec<(String, &str)> = bible.verses(&psalm[0])[0]
            .pieces()
            .into_iter()
            .map(|(kind, text)| (kind.map_or_default(crate::BreakKind::code), text))
            .collect();
        assert_eq!(
            lines,
            [
                ("q1".to_owned(), "The LORD is my shepherd;"),
                ("q2".to_owned(), "I shall lack nothing."),
            ]
        );
    }
}

#[cfg(test)]
mod spacing_tests {
    use super::*;
    use crate::Bible;

    #[test]
    fn bundled_text_has_no_space_after_an_opening_quote() {
        for (name, bytes) in BUNDLED {
            let bible = Bible::read(std::io::Cursor::new(bytes)).unwrap();
            for verse in bible
                .books
                .iter()
                .flat_map(|b| &b.chapters)
                .flat_map(|c| &c.verses)
            {
                assert!(
                    !verse.text.contains("“ ") && !verse.text.contains("( "),
                    "{name}: {}",
                    verse.text
                );
            }
        }
    }

    #[test]
    fn berean_genesis_one_reads_with_quotes_attached() {
        let (_, bytes) = BUNDLED.iter().find(|(n, _)| *n == "bsb").unwrap();
        let bible = Bible::read(std::io::Cursor::new(bytes)).unwrap();
        let text = |v: u16| {
            bible.books[0].chapters[0]
                .verses
                .iter()
                .find(|x| x.number == v)
                .unwrap()
                .text
                .clone()
        };
        assert_eq!(
            text(3),
            "And God said, “Let there be light,” and there was light."
        );
        assert!(text(5).contains("“day,”") && text(5).contains("“night.”"));
    }
}
