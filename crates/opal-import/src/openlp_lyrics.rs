//! The lyrics OpenLP stores in its databases (observed in sample data):
//!
//! ```xml
//! <?xml version='1.0' encoding='UTF-8'?>
//! <song version="1.0"><lyrics language="en">
//!   <verse type="v" label="1" lang="en"><![CDATA[Line one
//! Line two
//! [---]
//! {st}Bold{/st} line with a [G]chord]]></verse>
//! </lyrics></song>
//! ```
//!
//! `type` is a letter (`v`, `c`, `b`, `p`, `i`, `e`, `o`), a word
//! (`Verse`, `Chorus`) or `custom` for custom slides; `label` is the
//! number. Lines are separated by newlines. A line that is `[---]` is an
//! optional split, which OpenLP uses only when the text does not fit: it
//! becomes an optional break inside the slide. Any other `[-…-]` line, such
//! as `[--}{--]`, is a forced split and starts a new slide.
//! `{tag}…{/tag}` are formatting tags; `{br}` is a line break. Brackets
//! around a chord are a chord. Very old databases hold plain text, with
//! verses separated by blank lines.

use std::collections::BTreeSet;

use opal_model::Slide;

use crate::inline::{LineBuilder, looks_like_chord, named_tag_marks};

/// A verse as stored.
pub struct RawVerse {
    pub verse_type: String,
    pub label: String,
    pub lang: Option<String>,
    pub text: String,
}

/// The verses and the lyrics' language, or why they could not be read.
pub fn parse(stored: &str) -> Result<(Option<String>, Vec<RawVerse>), String> {
    let trimmed = stored.trim_start_matches('\u{feff}').trim();
    if !trimmed.starts_with('<') {
        let verses = trimmed
            .split("\n\n")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .enumerate()
            .map(|(i, text)| RawVerse {
                verse_type: "v".to_owned(),
                label: (i + 1).to_string(),
                lang: None,
                text: text.to_owned(),
            })
            .collect();
        return Ok((None, verses));
    }
    let doc = roxmltree::Document::parse(trimmed).map_err(|e| e.to_string())?;
    let Some(lyrics) = doc
        .root_element()
        .descendants()
        .find(|n| n.tag_name().name() == "lyrics")
    else {
        return Ok((None, Vec::new()));
    };
    let language = lyrics.attribute("language").map(str::to_owned);
    let verses = lyrics
        .children()
        .filter(|n| n.tag_name().name() == "verse")
        .enumerate()
        .map(|(i, verse)| RawVerse {
            verse_type: verse.attribute("type").unwrap_or("v").to_owned(),
            label: verse
                .attribute("label")
                .map_or_else(|| (i + 1).to_string(), str::to_owned),
            lang: verse.attribute("lang").map(str::to_owned),
            text: verse
                .descendants()
                .filter(roxmltree::Node::is_text)
                .filter_map(|n| n.text())
                .collect(),
        })
        .collect();
    Ok((language, verses))
}

/// A split marker: `Some(true)` for an optional split, `Some(false)` for a
/// forced one.
fn split(line: &str) -> Option<bool> {
    let line = line.trim();
    (line.starts_with("[-") && line.ends_with("-]") && line.len() >= 5)
        .then_some(line == opal_model::text::OPTIONAL_BREAK_MARKER)
}

/// A verse's text as slides. Formatting tags that are not recognised are
/// added to `unknown` and their text kept unformatted.
pub fn slides(text: &str, unknown: &mut BTreeSet<String>) -> Vec<Slide> {
    let mut slides = Vec::new();
    let mut slide = Slide::new();
    let mut builder = LineBuilder::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match split(line) {
            Some(true) => {
                slide.push(opal_model::Line::optional_break());
                continue;
            }
            Some(false) => {
                slides.push(std::mem::take(&mut slide));
                continue;
            }
            None => {}
        }
        read_line(line, &mut builder, &mut slide, unknown);
        slide.push(builder.finish());
    }
    slides.push(slide);
    slides
}

fn read_line(
    line: &str,
    builder: &mut LineBuilder,
    slide: &mut Slide,
    unknown: &mut BTreeSet<String>,
) {
    let mut rest = line;
    let mut text = String::new();
    while let Some(c) = rest.chars().next() {
        if c == '{'
            && let Some(close) = rest.find('}')
            && let Some(tag) = tag_name(&rest[1..close])
        {
            builder.text(&decode_entities(&std::mem::take(&mut text)));
            match tag {
                (true, _) => builder.pop(),
                (false, "br") => slide.push(builder.finish()),
                (false, "p") => builder.push(opal_model::text::Marks::default()),
                (false, name) => {
                    let marks = named_tag_marks(name).unwrap_or_else(|| {
                        unknown.insert(name.to_owned());
                        opal_model::text::Marks::default()
                    });
                    builder.push(marks);
                }
            }
            rest = &rest[close + 1..];
            continue;
        }
        if c == '['
            && let Some(close) = rest.find(']')
            && looks_like_chord(&rest[1..close])
        {
            builder.text(&decode_entities(&std::mem::take(&mut text)));
            builder.chord(&rest[1..close]);
            rest = &rest[close + 1..];
            continue;
        }
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    builder.text(&decode_entities(&text));
}

/// OpenLP's editors store text HTML-escaped, so a space can arrive as
/// `&nbsp;`. Decodes the named entities seen there and numeric ones; anything
/// else, such as a lone `&`, stays as it is.
fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let decoded = rest[1..]
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| entity(&rest[1..=end]).map(|c| (c, end + 2)));
        if let Some((c, len)) = decoded {
            out.push(c);
            rest = &rest[len..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

/// The character an entity's name (without `&` and `;`) stands for.
fn entity(name: &str) -> Option<char> {
    match name {
        "nbsp" => Some(' '),
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let digits = name.strip_prefix('#')?;
            let code = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };
            // A numeric non-breaking space is an ordinary space too.
            match char::from_u32(code)? {
                '\u{a0}' => Some(' '),
                c => Some(c),
            }
        }
    }
}

/// `{name}` or `{/name}`: whether it closes, and the name.
fn tag_name(inner: &str) -> Option<(bool, &str)> {
    let (closing, name) = match inner.strip_prefix('/') {
        Some(name) => (true, name),
        None => (false, inner),
    };
    (!name.is_empty()
        && name.len() <= 16
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    .then_some((closing, name))
}

#[cfg(test)]
mod tests {
    use opal_model::Line;

    use super::*;

    #[test]
    fn xml_verses() {
        let (language, verses) = parse(
            "<?xml version='1.0' encoding='UTF-8'?>\n<song version=\"1.0\"><lyrics language=\"en\"><verse type=\"v\" label=\"1\"><![CDATA[One\nTwo]]></verse><verse label=\"1\" type=\"c\"><![CDATA[Three]]></verse></lyrics></song>",
        )
        .unwrap();
        assert_eq!(language.as_deref(), Some("en"));
        assert_eq!(verses.len(), 2);
        assert_eq!(verses[1].verse_type, "c");
        assert_eq!(verses[0].text, "One\nTwo");
    }

    #[test]
    fn html_entities_are_decoded() {
        let mut unknown = BTreeSet::new();
        let slides = slides(
            "Faith&nbsp;&amp;&nbsp;hope &lt;b&gt; &quot;a&quot; it&#39;s &#x41;&#66; R&B &bogus; &#xZZ; &#;",
            &mut unknown,
        );
        assert_eq!(
            slides[0][0],
            Line::Text("Faith & hope <b> \"a\" it's AB R&B &bogus; &#xZZ; &#;".into())
        );
    }

    #[test]
    fn plain_text_verses() {
        let (_, verses) = parse("One\nTwo\n\nThree").unwrap();
        assert_eq!(verses.len(), 2);
        assert_eq!(verses[1].label, "2");
    }

    #[test]
    fn splits_tags_and_chords() {
        let mut unknown = BTreeSet::new();
        let slides = slides(
            "A [G]line [Repeat]\n[---]\n{st}Bold {r}red{/r}{/st}{br}next\n[--}{--]\n{tt}Title{/tt}",
            &mut unknown,
        );
        // The optional split stays inside the first slide; the forced one
        // starts a second.
        assert_eq!(slides.len(), 2);
        assert_eq!(slides[0][0], Line::Text("A [G]line \\[Repeat]".into()));
        assert!(slides[0][1].is_optional_break());
        assert_eq!(slides[0].len(), 4);
        assert!(
            matches!(&slides[0][2], Line::Runs(runs) if runs[1].marks.color.as_deref() == Some("#FF0000"))
        );
        assert_eq!(slides[1], vec![Line::Text("Title".into())]);
        assert!(unknown.contains("tt"));
    }
}
