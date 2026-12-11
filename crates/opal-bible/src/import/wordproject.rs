//! `WordProject` Bibles: the zip of web pages downloaded from
//! wordproject.org.
//!
//! The zip holds an `index.htm` that lists the books (each a link such as
//! `01/1.htm`, the folder number being the book, 1 Genesis to 66
//! Revelation, with its name as the link's words), and for each book a
//! folder of chapter pages (`01/1.htm`, `01/2.htm`). A chapter page's
//! `textBody` holds the verses: each starts with a `<span class="verse">`
//! holding its number, and its words follow, with line breaks and links
//! between. The translation's name is the `faded` line of the index page,
//! and its short name the end of the page title (`… - KJV`).

#![allow(clippy::case_sensitive_file_extension_comparisons)] // names are lower-cased first

use std::collections::HashMap;
use std::io::Read as _;

use super::markup;
use super::{Builder, ImportError, number};
use crate::bible::Bible;
use crate::books;

const MAX_PAGE: u64 = 16 * 1024 * 1024;

/// Whether a zip with these entry names is a `WordProject` Bible: an index
/// page and numbered book folders.
pub(super) fn is_wordproject(names: &[String]) -> bool {
    let lower: Vec<String> = names
        .iter()
        .map(|n| n.replace('\\', "/").to_ascii_lowercase())
        .collect();
    lower
        .iter()
        .any(|n| n == "index.htm" || n.ends_with("/index.htm"))
        && lower.iter().any(|n| {
            let mut parts = n.rsplit('/');
            let (file, folder) = (parts.next(), parts.next());
            folder.is_some_and(|f| f.len() == 2 && f.bytes().all(|b| b.is_ascii_digit()))
                && file.is_some_and(|f| f == "1.htm")
        })
}

pub(super) fn read_zip(bytes: Vec<u8>) -> Result<Bible, ImportError> {
    let unreadable = |e: &dyn std::fmt::Display| ImportError::Unreadable(e.to_string());
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| unreadable(&e))?;
    let mut pages: HashMap<String, String> = HashMap::new();
    for at in 0..archive.len() {
        let entry = archive.by_index(at).map_err(|e| unreadable(&e))?;
        let name = entry
            .name()
            .unwrap_or_default()
            .replace('\\', "/")
            .to_ascii_lowercase();
        if entry.is_dir() || !(name.ends_with(".htm") || name.ends_with(".html")) {
            continue;
        }
        let mut data = Vec::new();
        entry
            .take(MAX_PAGE)
            .read_to_end(&mut data)
            .map_err(|e| unreadable(&e))?;
        pages.insert(name, String::from_utf8_lossy(&data).into_owned());
    }
    // The index page nearest the top is the Bible's.
    let Some(index_name) = pages
        .keys()
        .filter(|n| *n == "index.htm" || n.ends_with("/index.htm"))
        .min_by_key(|n| n.len())
        .cloned()
    else {
        return Err(ImportError::Unreadable(
            "the zip has no index.htm; it is not a WordProject Bible".into(),
        ));
    };
    let base = index_name.trim_end_matches("index.htm").to_owned();
    let index = &pages[&index_name];

    let mut builder = Builder::default();
    if let Some(name) = element_text(index, "span", "faded") {
        builder.info.name = name;
    }
    if let Some(title) = tag_text(index, "title")
        && let Some((front, short)) = title.rsplit_once(" - ")
    {
        let short = short.trim();
        if short.len() <= 12 && !short.contains(' ') {
            short.clone_into(&mut builder.info.abbreviation);
        }
        if builder.info.name.is_empty() {
            front.trim().clone_into(&mut builder.info.name);
        }
    }

    let mut listed: Vec<(usize, String)> = Vec::new();
    for (href, title, inner) in anchors(index) {
        let Some((folder, file)) = href.split_once('/') else {
            continue;
        };
        let Ok(book) = folder.parse::<usize>() else {
            continue;
        };
        if folder.len() > 2 || !file.ends_with(".htm") || listed.iter().any(|(n, _)| *n == book) {
            continue;
        }
        let name = clean_name(&markup::plain(&inner, &|_, _| markup::Tag::Keep));
        let name = if name.is_empty() {
            clean_name(&title)
        } else {
            name
        };
        listed.push((book, name));
    }
    if listed.is_empty() {
        return Err(ImportError::Unreadable(
            "the index page lists no books; it is not a WordProject Bible".into(),
        ));
    }
    for (book, name) in listed {
        let id =
            books::by_number(book).map_or_else(|| format!("Book{book}"), |b| b.osis.to_owned());
        let at = builder.book(&id, Some(&name));
        for chapter in 1_u16.. {
            let Some(page) = pages.get(&format!("{base}{book:02}/{chapter}.htm")) else {
                break;
            };
            for (verse, text) in verses(page) {
                builder.start_verse(at, chapter, verse);
                builder.text(&text);
                builder.end_verse();
            }
        }
    }
    builder.finish()
}

/// A book's name from a link's words: `[2] Exodus` is `Exodus`.
fn clean_name(text: &str) -> String {
    let text = text.trim();
    let text = match text.strip_prefix('[').and_then(|t| t.split_once(']')) {
        Some((_, rest)) => rest,
        None => text,
    };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The `(href, title, inner html)` of each link in `html`.
fn anchors(html: &str) -> Vec<(String, String, String)> {
    let mut found = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("<a ").map(|n| n + from) {
        let Some(open_end) = lower[at..].find('>').map(|n| n + at) else {
            break;
        };
        let close = lower[open_end..]
            .find("</a>")
            .map_or(html.len(), |n| n + open_end);
        let tag = &html[at..open_end];
        found.push((
            attribute(tag, "href").unwrap_or_default(),
            attribute(tag, "title").unwrap_or_default(),
            html[open_end + 1..close].to_owned(),
        ));
        from = close.max(open_end);
    }
    found
}

/// The value of attribute `name` in `tag`.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(name).map(|n| n + from) {
        from = at + name.len();
        let before_ok = lower[..at].ends_with(char::is_whitespace);
        let rest = tag[from..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let rest = rest[1..].trim_start();
        let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let value = &rest[1..];
        return value.find(quote).map(|end| markup::entities(&value[..end]));
    }
    None
}

/// The words in the first `<tag>…</tag>`.
fn tag_text(html: &str, tag: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find(&format!("<{tag}"))?;
    let open_end = lower[start..].find('>')? + start + 1;
    let end = lower[open_end..].find(&format!("</{tag}"))? + open_end;
    let text = markup::plain(&html[open_end..end], &|_, _| markup::Tag::Keep);
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// The words in the first `<tag class="…class…">…</tag>`.
fn element_text(html: &str, tag: &str, class: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(start) = lower[from..].find(&format!("<{tag}")).map(|n| n + from) {
        let open_end = lower[start..].find('>')? + start + 1;
        from = open_end;
        let has_class = attribute(&html[start..open_end], "class")
            .is_some_and(|c| c.split_whitespace().any(|w| w.eq_ignore_ascii_case(class)));
        if has_class {
            let end = lower[open_end..].find(&format!("</{tag}"))? + open_end;
            let text = markup::plain(&html[open_end..end], &|_, _| markup::Tag::Keep);
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            return (!text.is_empty()).then_some(text);
        }
    }
    None
}

/// The verses of a chapter page: their numbers and words.
fn verses(page: &str) -> Vec<(u16, String)> {
    let lower = page.to_ascii_lowercase();
    // The `textBody` holds the verses; a page without one is read whole.
    let body = lower
        .find("textbody")
        .and_then(|at| lower[at..].find('>').map(|n| at + n + 1))
        .unwrap_or(0);
    let body_end = lower[body..]
        .find("</div>")
        .map_or(page.len(), |n| n + body);
    let html = &page[body..body_end];
    let mut found: Vec<(u16, String)> = Vec::new();
    let mut open = false;
    let mut rest = html;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            push(&mut found, open, rest);
            break;
        };
        push(&mut found, open, &rest[..at]);
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..=end];
        rest = &rest[end + 1..];
        let is_verse = tag
            .get(..5)
            .is_some_and(|t| t.eq_ignore_ascii_case("<span"))
            && attribute(tag, "class").is_some_and(|c| {
                c.split_whitespace()
                    .any(|w| w.eq_ignore_ascii_case("verse"))
            });
        if is_verse {
            let close = rest
                .to_ascii_lowercase()
                .find("</span>")
                .unwrap_or(rest.len());
            let label = markup::plain(&rest[..close], &|_, _| markup::Tag::Keep);
            rest = rest.get(close + 7..).unwrap_or("");
            let digits: String = label
                .trim()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let n = number(&digits)
                .or_else(|| attribute(tag, "id").as_deref().and_then(number))
                .or_else(|| found.last().map(|(n, _)| n + 1))
                .unwrap_or(1);
            found.push((n, String::new()));
            open = true;
        }
    }
    found
}

fn push(found: &mut [(u16, String)], open: bool, text: &str) {
    if let (true, Some((_, words))) = (open, found.last_mut()) {
        words.push_str(&markup::entities(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_verses_between_numbers() {
        let page = r#"<div class="textBody"><h3>Chapter 1</h3><!-- c --><p><span class="verse" id="1">1</span> In the start. <br /><span class="verse" id="2">02.</span> And <a>so</a> it &amp; was.</p></div><div>after</div>"#;
        assert_eq!(
            verses(page),
            [
                (1, " In the start. ".to_owned()),
                (2, " And so it & was.".to_owned())
            ]
        );
    }

    #[test]
    fn reads_links() {
        let html = r#"<li>[1] <a href="01/1.htm">Genesis <i></i></a></li><li><a href="02/1.htm" title="[2] Exodus">x</a></li>"#;
        let links = anchors(html);
        assert_eq!(links[0].0, "01/1.htm");
        assert_eq!(links[1].1, "[2] Exodus");
        assert_eq!(clean_name("[2] Exodus"), "Exodus");
    }
}
