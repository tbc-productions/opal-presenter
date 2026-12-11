//! OpenSong Bibles: `<bible>` holding `<b n="Genesis">` books, each with
//! `<c n="1">` chapters of `<v n="1">` verses.
//!
//! A book is named in the file's own language, so Opal matches its name
//! when it can, and otherwise takes its place in the file: a whole Bible
//! lists its 66 books in order, an Old Testament its 39, and a New
//! Testament its 27. A missing verse number follows the one before, and a
//! chapter may be written with its book's name (`Psalm 23`): its number is
//! the last word. A line break inside a verse starts a paragraph there.

use roxmltree::{Document, Node};

use super::{BookIds, Builder, number, skipped};

pub(super) fn read(doc: &Document<'_>, builder: &mut Builder) {
    let root = doc.root_element();
    if let Some(title) = root
        .children()
        .find(|n| n.has_tag_name("INFORMATION"))
        .and_then(|info| info.children().find(|n| n.has_tag_name("title")))
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        && builder.info.name.is_empty()
    {
        title.clone_into(&mut builder.info.name);
    }
    let found: Vec<Node<'_, '_>> = root.children().filter(|n| n.has_tag_name("b")).collect();
    // Where the first book sits among the 66, when names fail.
    let first = match found.len() {
        66 | 39 => Some(0),
        27 => Some(39),
        _ => None,
    };
    let mut ids = BookIds::default();
    for (position, book) in found.iter().enumerate() {
        let name = book.attribute("n").unwrap_or_default().trim();
        let numbered = name.parse::<usize>().ok();
        let hint = numbered.or_else(|| first.map(|first| first + position + 1));
        let name = if numbered.is_some() { "" } else { name };
        let id = ids.resolve(name, hint, 1000 + position);
        let at = builder.book(&id, Some(name));
        let mut chapter_number = 0;
        for chapter in book.children().filter(|n| n.has_tag_name("c")) {
            chapter_number = chapter
                .attribute("n")
                .and_then(|n| n.split_whitespace().last())
                .and_then(number)
                .unwrap_or(chapter_number + 1);
            let mut verse_number = 0;
            for verse in chapter.children().filter(|n| n.has_tag_name("v")) {
                verse_number = verse
                    .attribute("n")
                    .and_then(|n| n.split('-').next())
                    .and_then(number)
                    .unwrap_or(verse_number + 1);
                builder.start_verse(at, chapter_number, verse_number);
                let mut text = String::new();
                words(verse, &mut text);
                builder.lines(&text);
                builder.end_verse();
            }
        }
    }
}

/// A verse's words, with the line breaks in them.
fn words(node: Node<'_, '_>, out: &mut String) {
    for child in node.children() {
        if child.is_text() {
            out.push_str(child.text().unwrap_or_default());
        } else if child.has_tag_name("br") {
            out.push('\n');
        } else if child.is_element() && !skipped(child.tag_name().name()) {
            words(child, out);
        }
    }
}
