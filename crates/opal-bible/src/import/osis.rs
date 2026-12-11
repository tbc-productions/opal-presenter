//! OSIS (Open Scripture Information Standard) XML.
//!
//! Verses are found by their `osisID` (`Gen.1.1`), whether a verse element
//! holds its words or marks where they start (`sID`) and end (`eID`), so
//! the book and chapter elements around them are not needed.
//!
//! Paragraphs (`<p>`, or `<p sID>` milestones), lines of poetry (`<l>` or
//! `<l sID>`, indented by their `level`), line breaks (`<lb>`) and the
//! KJV's paragraph milestones (`<milestone type="x-p">`) mark where
//! paragraphs and lines start.
//!
//! `<q who="Jesus">` (or its `sID`/`eID` milestones) marks the words of
//! Jesus, `<title type="section">` a section heading, and a `<note>` that
//! is not a cross reference a footnote.

use roxmltree::{Document, Node};

use super::{Builder, number, set_rights, skipped, text_of};
use crate::bible::BreakKind;

pub(super) fn read(doc: &Document<'_>, builder: &mut Builder) {
    let root = doc.root_element();
    if let Some(text) = root.children().find(|n| n.has_tag_name("osisText")) {
        if let Some(work) = text.attribute("osisIDWork") {
            work.clone_into(&mut builder.info.abbreviation);
        }
        if let Some(lang) = text.attribute(("http://www.w3.org/XML/1998/namespace", "lang")) {
            builder.info.language = Some(lang.to_owned());
        }
        if let Some(work) = text
            .descendants()
            .find(|n| n.has_tag_name("header"))
            .and_then(|h| h.children().find(|n| n.has_tag_name("work")))
        {
            let field = |name: &str| {
                work.children()
                    .find(|n| n.has_tag_name(name))
                    .and_then(|n| n.text())
                    .map(|t| t.trim().to_owned())
                    .filter(|t| !t.is_empty())
            };
            if let Some(title) = field("title") {
                builder.info.name = title;
            }
            set_rights(&mut builder.info, field("rights"));
        }
    }
    if builder.info.name.is_empty() {
        builder.info.name.clone_from(&builder.info.abbreviation);
    }
    walk(root, builder, &mut Vec::new());
}

/// The book, chapter and verse of an `osisID` such as `Gen.1.1` (the first,
/// when several are listed).
fn verse_id(id: &str) -> Option<(&str, u16, u16)> {
    let first = id.split_whitespace().next()?;
    let mut parts = first.split('.');
    let (book, chapter, verse) = (parts.next()?, parts.next()?, parts.next()?);
    Some((book, number(chapter)?, number(verse)?))
}

/// Whether `node` is a quotation of Jesus.
fn jesus(node: Node<'_, '_>) -> bool {
    node.attribute("who")
        .is_some_and(|who| who.eq_ignore_ascii_case("jesus"))
}

/// `quotes` holds the `sID`s of the quotations of Jesus open as
/// milestones.
fn walk(node: Node<'_, '_>, builder: &mut Builder, quotes: &mut Vec<String>) {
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
            "title" if child.attribute("type") == Some("section") => {
                let text = text_of(child, &|n| n.has_tag_name("note"));
                builder.heading("s1", &text);
                continue;
            }
            "note"
                if child
                    .attribute("type")
                    .is_none_or(|t| !t.eq_ignore_ascii_case("crossReference")) =>
            {
                let text = text_of(child, &|n| {
                    n.has_tag_name("reference") && n.attribute("type") == Some("annotateRef")
                });
                builder.note(&text);
                continue;
            }
            "q" => {
                if let Some(end) = child.attribute("eID") {
                    if let Some(at) = quotes.iter().position(|id| id == end) {
                        quotes.remove(at);
                        builder.end_wj();
                    }
                    continue;
                }
                if jesus(child) {
                    if let Some(start) = child.attribute("sID") {
                        quotes.push(start.to_owned());
                        builder.start_wj();
                    } else {
                        builder.start_wj();
                        walk(child, builder, quotes);
                        builder.end_wj();
                    }
                    continue;
                }
            }
            _ => {}
        }
        if skipped(name) {
            continue;
        }
        if name == "verse" {
            if child.attribute("eID").is_some() {
                builder.end_verse();
                continue;
            }
            let Some((book, chapter, verse)) = child.attribute("osisID").and_then(verse_id) else {
                continue;
            };
            let book = builder.book(book, None);
            builder.start_verse(book, chapter, verse);
            if child.attribute("sID").is_none() {
                // The verse holds its words.
                walk(child, builder, quotes);
                builder.end_verse();
            }
            continue;
        }
        // Where a paragraph or line of poetry ends, words still separate.
        if child.attribute("eID").is_some() {
            builder.text(" ");
            continue;
        }
        match name {
            "p" => builder.mark(BreakKind::Paragraph),
            "l" => builder.mark(BreakKind::poetry(
                child
                    .attribute("level")
                    .and_then(|l| l.trim().parse().ok())
                    .unwrap_or(1),
            )),
            "lb" if child.attribute("type") != Some("x-end-paragraph") => {
                builder.mark(BreakKind::Paragraph);
            }
            "milestone" if child.attribute("type") == Some("x-p") => {
                builder.mark(BreakKind::Paragraph);
            }
            "lg" | "lb" => builder.text(" "),
            _ => {}
        }
        if name == "div"
            && child.attribute("type") == Some("book")
            && let Some(id) = child.attribute("osisID")
        {
            builder.book(id, None);
        }
        walk(child, builder, quotes);
        if matches!(name, "p" | "l" | "lg") {
            builder.text(" ");
        }
    }
}
