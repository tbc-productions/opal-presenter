//! JSON Bible, the format the `FreeShow` app uses for Bibles, from its published
//! types (<https://github.com/ChurchApps/json-bible>, MIT).
//!
//! A file is one JSON object: `name`, an optional `abbreviation`,
//! `metadata` (optional `title`, `identifier`, `language`, `copyright`,
//! `publisher` and others), and `books`. Each book has a `number` (1
//! Genesis to 66 Revelation), a `name`, optional `abbreviation` and `id`,
//! and `chapters`; each chapter a `number` and `verses`; each verse a
//! `number`, an optional `endNumber` (verses printed together) and `text`.
//!
//! Verse text may carry the format's markdown-like marks: notes (`*{…}*`)
//! are footnotes, headings (`# … #`) section headings, and `!{…}!` the
//! words of Jesus. Bold, italic, underlined and struck-through words keep
//! their words without the marks. A `¶` starts a paragraph, as does a line
//! break between words.

use serde_json::Value;

use super::{Builder, number};
use crate::bible::BreakKind;
use crate::books;

/// Whether `text` looks like a JSON Bible: an object with `books`.
pub(crate) fn detect(text: &str) -> bool {
    let start = text.trim_start_matches('\u{feff}').trim_start();
    start.starts_with('{')
        && serde_json::from_str::<Value>(start).is_ok_and(|v| v["books"].is_array())
}

pub(super) fn read(text: &str, builder: &mut Builder) {
    let Ok(bible) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return;
    };
    let field = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let metadata = &bible["metadata"];
    if builder.info.name.is_empty() {
        builder.info.name = field(&bible["name"])
            .or_else(|| field(&metadata["title"]))
            .unwrap_or_default();
    }
    if builder.info.abbreviation.is_empty() {
        builder.info.abbreviation = field(&bible["abbreviation"])
            .or_else(|| field(&metadata["identifier"]))
            .unwrap_or_default();
    }
    if builder.info.language.is_none() {
        builder.info.language = field(&metadata["language"]);
    }
    if builder.info.attribution.is_none() {
        builder.info.attribution =
            field(&metadata["copyright"]).or_else(|| field(&metadata["publisher"]));
    }
    for book in bible["books"].as_array().into_iter().flatten() {
        let numbered = book["number"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|n| n.checked_sub(1))
            .and_then(|n| books::BOOKS.get(n));
        let by_code = book["id"].as_str().and_then(books::by_usfm);
        let id = numbered.or(by_code).map_or_else(
            || {
                field(&book["id"])
                    .or_else(|| field(&book["name"]))
                    .unwrap_or_default()
            },
            |b| b.osis.to_owned(),
        );
        if id.is_empty() {
            continue;
        }
        let at = builder.book(&id, field(&book["name"]).as_deref());
        for chapter in book["chapters"].as_array().into_iter().flatten() {
            let Some(c) = chapter["number"]
                .as_u64()
                .and_then(|n| number(&n.to_string()))
            else {
                continue;
            };
            for verse in chapter["verses"].as_array().into_iter().flatten() {
                let Some(v) = verse["number"]
                    .as_u64()
                    .and_then(|n| number(&n.to_string()))
                else {
                    continue;
                };
                builder.start_verse(at, c, v);
                marked(verse["text"].as_str().unwrap_or_default(), builder);
                builder.end_verse();
            }
        }
    }
}

/// Adds a verse's text with its marks to the current verse.
fn marked(text: &str, builder: &mut Builder) {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut rest = text.trim();
    while !rest.is_empty() {
        let next = ["*{", "# ", "!{", "}!", "¶", "\n"]
            .iter()
            .filter_map(|mark| rest.find(mark).map(|at| (at, *mark)))
            .min();
        let Some((at, mark)) = next else {
            builder.text(&plain(rest));
            break;
        };
        builder.text(&plain(&rest[..at]));
        let after = &rest[at + mark.len()..];
        rest = match mark {
            "*{" | "# " => {
                let close = if mark == "*{" { "}*" } else { " #" };
                if let Some(end) = after.find(close) {
                    let inside = plain(&after[..end]);
                    if mark == "*{" {
                        builder.note(&inside);
                    } else {
                        builder.heading("s1", &inside);
                    }
                    &after[end + close.len()..]
                } else {
                    builder.text(&plain(mark));
                    after
                }
            }
            "!{" => {
                builder.start_wj();
                after
            }
            "}!" => {
                builder.end_wj();
                after
            }
            _ => {
                builder.mark(BreakKind::Paragraph);
                after
            }
        };
    }
    builder.end_wj();
}

/// Words without the format's bold, italic, underline and strike-through
/// marks.
fn plain(text: &str) -> String {
    let mut out = text.to_owned();
    for mark in ["**", "__", "++", "~~", "*"] {
        out = out.replace(mark, "");
    }
    // A lone underscore marks italics; words never contain one.
    out.replace('_', "")
}

#[cfg(test)]
mod tests {
    use crate::bible::Heading;
    use crate::import::import;

    const BIBLE: &str = r##"{
      "name": "Sample Bible", "abbreviation": "SMP",
      "metadata": {"language": "en", "copyright": "Public domain", "custom": 1},
      "books": [
        {"number": 43, "name": "John", "id": "JHN", "chapters": [
          {"number": 3, "header": "Born again", "verses": [
            {"number": 16, "text": "For God so **loved** the world,*{Or: in this way}* that he gave !{his only Son}!."},
            {"number": 17, "endNumber": 18, "text": "# A heading # For God did not send\nhis Son ¶ to condemn."}
          ]}
        ]},
        {"number": 1, "name": "Génesis", "chapters": [
          {"number": 1, "verses": [{"number": 1, "text": "En el principio."}]}
        ]}
      ]
    }"##;

    #[test]
    fn reads_books_verses_and_details_without_marks() {
        let bible = import(&[BIBLE]).unwrap();
        assert_eq!(bible.info.name, "Sample Bible");
        assert_eq!(bible.info.abbreviation, "SMP");
        assert_eq!(bible.info.language.as_deref(), Some("en"));
        assert_eq!(bible.info.attribution.as_deref(), Some("Public domain"));
        let ids: Vec<&str> = bible.books.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["Gen", "John"], "books in canonical order");
        assert_eq!(bible.books[0].name, "Génesis");
        let verses = &bible.books[1].chapters[0].verses;
        assert_eq!(
            verses[0].text,
            "For God so loved the world, that he gave his only Son."
        );
        assert_eq!(verses[1].number, 17);
        assert_eq!(verses[1].text, "For God did not send his Son to condemn.");
        // The heading starts verse 17; the note follows “world,”; “his
        // only Son” are the words of Jesus.
        assert_eq!(verses[1].headings, [Heading::new("s1", "A heading")]);
        assert_eq!(verses[0].notes[0].text, "Or: in this way");
        assert_eq!(verses[0].notes[0].at, verses[0].text.find(" that").unwrap());
        let son = verses[0].text.find("his only Son").unwrap();
        assert_eq!(verses[0].wj, [son..son + "his only Son".len()]);
    }
}
