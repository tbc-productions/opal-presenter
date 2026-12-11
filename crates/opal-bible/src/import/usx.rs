//! USX (Unified Scripture XML), one book per file: `<book code>`, chapter
//! milestones (`<chapter number>`) and verse milestones (`<verse number
//! sid>` … `<verse eid>`). Older files without `eid` end a verse at the
//! next verse, chapter or end of the book. A `<para>`'s style marks where a
//! paragraph or a line of poetry starts, as USFM's markers do.
//!
//! `<char style="wj">` marks the words of Jesus, `<para style="s1">` (`s`,
//! `s1` to `s3`) a section heading, and `<note style="f">` a footnote (its
//! `fr` and caller left out).

use roxmltree::{Document, Node};

use super::{Builder, ParagraphStyle, number, paragraph_style, skipped, text_of};
use crate::books;

pub(super) fn read(doc: &Document<'_>, builder: &mut Builder) {
    let root = doc.root_element();
    let Some(code) = root
        .children()
        .find(|n| n.has_tag_name("book"))
        .and_then(|n| n.attribute("code"))
    else {
        return;
    };
    let id = books::by_usfm(code).map_or_else(|| code.to_owned(), |b| b.osis.to_owned());
    // The book's heading (`\h`), if given, is its name in this translation.
    let name = root
        .descendants()
        .find(|n| n.has_tag_name("para") && n.attribute("style") == Some("h"))
        .and_then(|n| n.text())
        .map(str::to_owned);
    let book = builder.book(&id, name.as_deref());
    let mut chapter = 0;
    walk(root, builder, book, &mut chapter);
    builder.end_verse();
}

fn walk(node: Node<'_, '_>, builder: &mut Builder, book: usize, chapter: &mut u16) {
    for child in node.children() {
        if child.is_text() {
            builder.text(child.text().unwrap_or_default());
            continue;
        }
        if !child.is_element() {
            continue;
        }
        let name = child.tag_name().name();
        match name {
            "book" => {}
            "chapter" => {
                builder.end_verse();
                if let Some(n) = child.attribute("number").and_then(number) {
                    *chapter = n;
                }
            }
            "verse" => {
                builder.end_verse();
                if child.attribute("eid").is_none()
                    && *chapter > 0
                    && let Some(n) = child.attribute("number").and_then(number)
                {
                    builder.start_verse(book, *chapter, n);
                }
            }
            "para"
                if let Some(kind) = child.attribute("style").and_then(|s| match s {
                    "s" | "s1" => Some("s1"),
                    "s2" => Some("s2"),
                    "s3" | "s4" => Some("s3"),
                    _ => None,
                }) =>
            {
                let text = text_of(child, &|n| n.has_tag_name("note"));
                builder.heading(kind, &text);
            }
            "note" if child.attribute("style") == Some("f") => {
                let text = text_of(child, &|n| {
                    n.has_tag_name("char") && n.attribute("style") == Some("fr")
                });
                builder.note(&text);
            }
            "char" if child.attribute("style") == Some("wj") => {
                builder.start_wj();
                walk(child, builder, book, chapter);
                builder.end_wj();
            }
            // Headings and other paragraphs that are not verse text.
            "para"
                if child.attribute("style").is_some_and(|s| {
                    matches!(
                        s,
                        "h" | "toc1"
                            | "toc2"
                            | "toc3"
                            | "mt"
                            | "mt1"
                            | "mt2"
                            | "r"
                            | "d"
                            | "ms"
                            | "ms1"
                    )
                }) => {}
            _ if skipped(name) => {}
            _ => {
                // Paragraphs separate words; their style says whether a
                // paragraph or a line of poetry starts.
                if name == "para" {
                    match child.attribute("style").and_then(paragraph_style) {
                        Some(ParagraphStyle::Starts(kind)) => builder.mark(kind),
                        Some(ParagraphStyle::Continues) => {
                            builder.unmark();
                            builder.text(" ");
                        }
                        None => builder.text(" "),
                    }
                }
                walk(child, builder, book, chapter);
            }
        }
    }
}
