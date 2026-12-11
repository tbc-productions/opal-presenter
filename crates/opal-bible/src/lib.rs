//! Bible files, reference parsing, search and the API.Bible client.
//!
//! - [`books`]: the books of the Bible and how each format names them.
//! - [`reference`]: reading references people type, such as `Jn 3:16-18`.
//! - [`bible`]: a translation in memory, and the `.opal-bible` file.
//! - [`import`]: Bible files in other formats.

#![cfg_attr(
    test,
    allow(
        clippy::single_range_in_vec_init,
        reason = "a verse often has one stretch of the words of Jesus"
    )
)]

pub mod bible;
pub mod books;
pub mod bundled;
pub mod fetch;
pub mod import;
pub mod known;
pub mod reference;

pub use bible::{
    Bible, BibleError, BibleInfo, Book, BreakKind, Chapter, Heading, Note, PassageVerse,
    SearchIndex, Verse, VerseBreak,
};
pub use books::BookInfo;
pub use reference::{Passage, Point, ReferenceError, Separators, parse, parse_with};
