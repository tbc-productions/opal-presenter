//! Words out of the light markup (OSIS, GBF, `ThML`, HTML) some Bible files
//! carry inside their verses.

use crate::bible::BreakKind;

/// What a tag does to the words around it.
pub(crate) enum Tag {
    /// Its words stay; the tag itself goes.
    Keep,
    /// A line or paragraph break: a space.
    Break,
    /// Where a paragraph or line of poetry starts.
    Mark(BreakKind),
    /// It, and everything up to its closing tag, goes (notes, headings).
    Drop,
    /// It, and everything up to its closing tag, is a footnote.
    Note,
    /// It, and everything up to its closing tag, is a section heading.
    Heading,
    /// Its words, up to its closing tag, are the words of Jesus.
    Wj,
    /// The words of Jesus start here (a milestone, or GBF's `<FR>`).
    WjStart,
    /// The words of Jesus end here.
    WjEnd,
}

/// A piece of marked-up text: words, or where a paragraph or line starts.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    /// Words.
    Words(String),
    /// A paragraph or a line of poetry starts.
    Mark(BreakKind),
    /// A footnote, after the words before it.
    Note(String),
    /// A section heading.
    Heading(String),
    /// The words of Jesus start.
    WjStart,
    /// The words of Jesus end.
    WjEnd,
}

/// `text` without its tags. `classify` is given a tag's lower-case name and
/// the whole tag; entities such as `&amp;` and `&#8217;` become letters.
/// Marks are spaces.
pub(crate) fn plain(text: &str, classify: &dyn Fn(&str, &str) -> Tag) -> String {
    pieces(text, classify)
        .into_iter()
        .map(|piece| match piece {
            Piece::Words(words) => words,
            Piece::Mark(_) => " ".to_owned(),
            _ => String::new(),
        })
        .collect()
}

/// `text` without its tags, as words and the marks between them.
pub(crate) fn pieces(text: &str, classify: &dyn Fn(&str, &str) -> Tag) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // For each open element: its name, and whether its words are the
    // words of Jesus.
    let mut elements: Vec<(String, bool)> = Vec::new();
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let tag = &rest[open..=open + close];
        rest = &rest[open + close + 1..];
        let inner = tag[1..tag.len() - 1].trim();
        let closing = inner.starts_with('/');
        let selfclosing = inner.ends_with('/');
        let name = name_of(inner);
        let flush = |out: &mut String, pieces: &mut Vec<Piece>, piece: Piece| {
            pieces.push(Piece::Words(entities(&std::mem::take(out))));
            pieces.push(piece);
        };
        let kind = classify(&name, tag);
        if closing && matches!(kind, Tag::Keep | Tag::Wj) {
            if let Some(at) = elements.iter().rposition(|(n, _)| *n == name) {
                let (_, wj) = elements.remove(at);
                if wj {
                    flush(&mut out, &mut pieces, Piece::WjEnd);
                }
            }
            continue;
        }
        match kind {
            Tag::Keep if !selfclosing => elements.push((name, false)),
            Tag::Keep => {}
            Tag::Wj if selfclosing => {}
            Tag::Wj => {
                elements.push((name, true));
                flush(&mut out, &mut pieces, Piece::WjStart);
            }
            Tag::WjStart => flush(&mut out, &mut pieces, Piece::WjStart),
            Tag::WjEnd => flush(&mut out, &mut pieces, Piece::WjEnd),
            Tag::Break => out.push(' '),
            Tag::Mark(kind) => flush(&mut out, &mut pieces, Piece::Mark(kind)),
            Tag::Drop | Tag::Note | Tag::Heading if closing || selfclosing => {}
            Tag::Drop | Tag::Note | Tag::Heading => {
                // Up to the next tag of the same name (its end).
                let mut after = rest;
                let mut inside = String::new();
                loop {
                    let Some(next) = after.find('<') else {
                        rest = "";
                        break;
                    };
                    inside.push_str(&after[..next]);
                    let Some(end) = after[next..].find('>') else {
                        rest = "";
                        break;
                    };
                    let found = &after[next + 1..next + end];
                    after = &after[next + end + 1..];
                    if name_of(found.trim()) == name {
                        rest = after;
                        break;
                    }
                }
                let inside = entities(&inside);
                match kind {
                    Tag::Note => flush(&mut out, &mut pieces, Piece::Note(inside)),
                    Tag::Heading => flush(&mut out, &mut pieces, Piece::Heading(inside)),
                    _ => {}
                }
            }
        }
    }
    out.push_str(rest);
    pieces.push(Piece::Words(entities(&out)));
    pieces
}

/// A tag's name, lower case: `<Note type="x">`, `</note>` and `<lb/>` give
/// `note`, `note` and `lb`.
fn name_of(inner: &str) -> String {
    inner
        .trim_start_matches('/')
        .split(|c: char| c.is_whitespace() || c == '/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// `text` with character references turned into the characters.
pub(crate) fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest.find(';').filter(|end| *end <= 10).and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                _ => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end))
        });
        if let Some((c, end)) = decoded {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tags_and_keeps_words() {
        let classify = |name: &str, _: &str| match name {
            "note" | "rf" => Tag::Drop,
            "lb" => Tag::Break,
            _ => Tag::Keep,
        };
        assert_eq!(
            plain(
                "In <w lemma=\"x\">the</w> start<note n=\"1\">a <i>note</i></note>.<lb/>Next &amp; &#8217;s <RF>gbf<Rf>end",
                &classify
            ),
            "In the start. Next & ’s end"
        );
        assert_eq!(plain("a < b", &classify), "a < b");
    }

    #[test]
    fn notes_headings_and_words_of_jesus_are_kept() {
        let classify = |name: &str, _: &str| match name {
            "note" => Tag::Note,
            "title" => Tag::Heading,
            "q" => Tag::Wj,
            _ => Tag::Keep,
        };
        assert_eq!(
            pieces(
                "<title>The <hi>Head</hi></title>He said <q who=\"Jesus\"><hi>Come</hi></q>.<note>A note</note>",
                &classify
            ),
            [
                Piece::Words(String::new()),
                Piece::Heading("The Head".into()),
                Piece::Words("He said ".into()),
                Piece::WjStart,
                Piece::Words("Come".into()),
                Piece::WjEnd,
                Piece::Words(".".into()),
                Piece::Note("A note".into()),
                Piece::Words(String::new()),
            ]
        );
    }

    #[test]
    fn marks_come_between_the_words() {
        let classify = |name: &str, _: &str| match name {
            "l" => Tag::Mark(BreakKind::Poetry(2)),
            _ => Tag::Keep,
        };
        assert_eq!(
            pieces("One &amp;<l>two", &classify),
            [
                Piece::Words("One &".into()),
                Piece::Mark(BreakKind::Poetry(2)),
                Piece::Words("two".into()),
            ]
        );
    }
}
