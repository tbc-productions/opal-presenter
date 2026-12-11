//! Zefania XML: `<XMLBIBLE>` with `<BIBLEBOOK bnumber>`, `<CHAPTER cnumber>`
//! and `<VERS vnumber>`. Books are numbered 1 (Genesis) to 66
//! (Revelation); other numbers are kept as `Book<n>`. A break in a verse
//! (`<BR art="x-p">` a paragraph, `<BR art="x-nl">` a new line) marks where
//! a paragraph starts.
//!
//! A `<CAPTION>` is a section heading for the verse after it, a `<NOTE>` a
//! footnote, and red text (`<STYLE css="color:red">`) the words of Jesus.

use roxmltree::{Document, Node};

use super::{Builder, number, set_rights, skipped, text_of};
use crate::bible::BreakKind;
use crate::books;

pub(super) fn read(doc: &Document<'_>, builder: &mut Builder) {
    let root = doc.root_element();
    if let Some(info) = root.children().find(|n| n.has_tag_name("INFORMATION")) {
        let field = |name: &str| {
            info.children()
                .find(|n| n.has_tag_name(name))
                .and_then(|n| n.text())
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
        };
        builder.info.name = field("title").unwrap_or_default();
        builder.info.abbreviation = field("identifier").unwrap_or_default();
        builder.info.language = field("language");
        set_rights(&mut builder.info, field("rights"));
    }
    if builder.info.name.is_empty() {
        root.attribute("biblename")
            .unwrap_or_default()
            .clone_into(&mut builder.info.name);
    }
    if builder.info.abbreviation.is_empty() {
        builder.info.abbreviation.clone_from(&builder.info.name);
    }
    for book in root.children().filter(|n| n.has_tag_name("BIBLEBOOK")) {
        let Some(n) = book.attribute("bnumber").and_then(number) else {
            continue;
        };
        let id = books::by_number(usize::from(n))
            .map_or_else(|| format!("Book{n}"), |b| b.osis.to_owned());
        let at = builder.book(&id, book.attribute("bname"));
        for chapter in book.children().filter(|n| n.has_tag_name("CHAPTER")) {
            let Some(c) = chapter.attribute("cnumber").and_then(number) else {
                continue;
            };
            for child in chapter.children().filter(Node::is_element) {
                if child.has_tag_name("CAPTION") {
                    builder.heading("s1", &text_of(child, &|_| false));
                    continue;
                }
                if !child.has_tag_name("VERS") {
                    continue;
                }
                let Some(v) = child.attribute("vnumber").and_then(number) else {
                    continue;
                };
                builder.start_verse(at, c, v);
                words(child, builder);
                builder.end_verse();
            }
        }
    }
}

fn words(node: Node<'_, '_>, builder: &mut Builder) {
    for child in node.children() {
        if child.is_text() {
            builder.text(child.text().unwrap_or_default());
        } else if child.has_tag_name("BR") {
            match child.attribute("art") {
                Some("x-p" | "x-nl") => builder.mark(BreakKind::Paragraph),
                _ => builder.text(" "),
            }
        } else if child.has_tag_name("NOTE") {
            builder.note(&text_of(child, &|_| false));
        } else if child.has_tag_name("CAPTION") {
            builder.heading("s1", &text_of(child, &|_| false));
        } else if child.has_tag_name("STYLE") && red(child) {
            builder.start_wj();
            words(child, builder);
            builder.end_wj();
        } else if child.is_element() && !skipped(child.tag_name().name()) {
            words(child, builder);
        }
    }
}

/// Whether a `<STYLE>` colours its words red, as Bibles print the words of
/// Jesus.
fn red(node: Node<'_, '_>) -> bool {
    let css = node
        .attribute("css")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let css: String = css.chars().filter(|c| !c.is_whitespace()).collect();
    [
        "color:red",
        "color:#ff0000",
        "color:#f00",
        "color:#c00",
        "color:#cc0000",
    ]
    .iter()
    .any(|red| css.contains(red))
}
