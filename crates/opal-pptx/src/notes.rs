//! A slide's speaker notes: the words of its notes page, with the
//! formatting their author gave them (bold, italic, underlined and struck
//! through words; bullets and numbers).

/// A stretch of a slide's notes with formatting of its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent marks of the text, each as its author set it"
)]
pub struct NoteMark {
    /// Its first character in the notes, counted in characters.
    pub start: usize,
    /// The character after its last.
    pub end: usize,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
}

impl NoteMark {
    /// Whether it marks anything.
    fn any(self) -> bool {
        self.bold || self.italic || self.underline || self.strike
    }

    /// Whether `other` looks the same.
    fn same_look(self, other: Self) -> bool {
        (self.bold, self.italic, self.underline, self.strike)
            == (other.bold, other.italic, other.underline, other.strike)
    }
}

/// One paragraph: its words and their marks, counted from its start.
#[derive(Default)]
struct Paragraph {
    text: Vec<char>,
    marks: Vec<NoteMark>,
}

impl Paragraph {
    fn push(&mut self, text: &str, look: NoteMark) {
        let start = self.text.len();
        // A vertical tab is how some files keep a line break.
        self.text
            .extend(text.chars().map(|c| if c == '\u{b}' { '\n' } else { c }));
        let end = self.text.len();
        if !look.any() || end == start {
            return;
        }
        match self.marks.last_mut() {
            Some(last) if last.end == start && last.same_look(look) => last.end = end,
            _ => self.marks.push(NoteMark { start, end, ..look }),
        }
    }

    /// Drops the white space at its end, and what marked only that.
    fn trim_end(&mut self) {
        while self.text.last().is_some_and(|c| c.is_whitespace()) {
            self.text.pop();
        }
        let end = self.text.len();
        self.marks.retain_mut(|mark| {
            mark.end = mark.end.min(end);
            mark.start < mark.end
        });
    }

    fn is_blank(&self) -> bool {
        self.text.iter().all(|c| c.is_whitespace())
    }
}

/// The words of a notes page and their formatting: its body placeholder's
/// paragraphs, a line each, a bulleted one after "• " and a numbered one
/// after its number, indented two spaces a level. The page's other boxes
/// (the slide's picture, the page number, the date, headers and footers)
/// aren't notes.
pub(crate) fn read(xml: &str) -> (String, Vec<NoteMark>) {
    let Ok(xml) = roxmltree::Document::parse(xml) else {
        return (String::new(), Vec::new());
    };
    let mut paragraphs: Vec<Paragraph> = Vec::new();
    // The number each level's list has reached.
    let mut counts: Vec<u32> = Vec::new();
    for shape in xml.descendants().filter(|node| node.has_tag_name("sp")) {
        let body = shape
            .descendants()
            .any(|node| node.has_tag_name("ph") && node.attribute("type") == Some("body"));
        if !body {
            continue;
        }
        let found = shape
            .children()
            .filter(|node| node.has_tag_name("txBody"))
            .flat_map(|text| text.children().filter(|node| node.has_tag_name("p")));
        for paragraph in found {
            let mut line = Paragraph::default();
            line.push(&lead(paragraph, &mut counts), NoteMark::default());
            for part in paragraph.children() {
                match part.tag_name().name() {
                    // Runs and fields (a field's shown text is in its `t`).
                    "r" | "fld" => {
                        let look = look(part);
                        for text in part.children().filter(|node| node.has_tag_name("t")) {
                            line.push(text.text().unwrap_or_default(), look);
                        }
                    }
                    "br" => line.push("\n", NoteMark::default()),
                    _ => {}
                }
            }
            line.trim_end();
            paragraphs.push(line);
        }
    }
    // Blank lines inside the notes are the author's; those around aren't.
    let first = paragraphs.iter().position(|line| !line.is_blank());
    let last = paragraphs.iter().rposition(|line| !line.is_blank());
    let (Some(first), Some(last)) = (first, last) else {
        return (String::new(), Vec::new());
    };
    let mut text = String::new();
    let mut marks = Vec::new();
    let mut at = 0;
    for (n, line) in paragraphs[first..=last].iter().enumerate() {
        if n > 0 {
            text.push('\n');
            at += 1;
        }
        marks.extend(line.marks.iter().map(|mark| NoteMark {
            start: mark.start + at,
            end: mark.end + at,
            ..*mark
        }));
        text.extend(&line.text);
        at += line.text.len();
    }
    (text, marks)
}

/// How a run looks, from its own properties.
fn look(run: roxmltree::Node<'_, '_>) -> NoteMark {
    let Some(properties) = run.children().find(|node| node.has_tag_name("rPr")) else {
        return NoteMark::default();
    };
    let on = |name: &str| matches!(properties.attribute(name), Some("1" | "true"));
    let set = |name: &str, off: &str| properties.attribute(name).is_some_and(|value| value != off);
    NoteMark {
        bold: on("b"),
        italic: on("i"),
        underline: set("u", "none"),
        strike: set("strike", "noStrike"),
        ..NoteMark::default()
    }
}

/// What a paragraph starts with: its indent, then its bullet or number.
/// `counts` keeps each level's number between paragraphs.
fn lead(paragraph: roxmltree::Node<'_, '_>, counts: &mut Vec<u32>) -> String {
    let properties = paragraph.children().find(|node| node.has_tag_name("pPr"));
    let level = properties
        .and_then(|node| node.attribute("lvl"))
        .and_then(|level| level.parse::<usize>().ok())
        .unwrap_or(0)
        .min(8);
    let child =
        |name: &str| properties.and_then(|node| node.children().find(|c| c.has_tag_name(name)));
    // Deeper lists start again after this paragraph.
    counts.truncate(level + 1);
    let mark = if let Some(numbered) = child("buAutoNum") {
        counts.resize(level + 1, 0);
        let start = numbered
            .attribute("startAt")
            .and_then(|start| start.parse::<u32>().ok())
            .unwrap_or(1);
        counts[level] = if counts[level] == 0 {
            start
        } else {
            counts[level] + 1
        };
        number(
            counts[level],
            numbered.attribute("type").unwrap_or_default(),
        )
    } else {
        // A list stops at a paragraph without a number.
        counts.truncate(level);
        if child("buChar").is_some() {
            "• ".to_owned()
        } else {
            return String::new();
        }
    };
    format!("{}{mark}", "  ".repeat(level))
}

/// A list's number as its kind writes it: "3. ", "c) ", "(C) ".
fn number(n: u32, kind: &str) -> String {
    let lower = kind.to_ascii_lowercase();
    let figure = if lower.starts_with("alphalc") {
        letters(n, b'a')
    } else if lower.starts_with("alphauc") {
        letters(n, b'A')
    } else {
        n.to_string()
    };
    if lower.ends_with("parenboth") {
        format!("({figure}) ")
    } else if lower.ends_with("parenr") {
        format!("{figure}) ")
    } else {
        format!("{figure}. ")
    }
}

/// `n` in letters: a to z, then aa, ab and on.
fn letters(mut n: u32, first: u8) -> String {
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(first + u8::try_from(n % 26).unwrap_or(0));
        n /= 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

    fn page(paragraphs: &str) -> String {
        format!(
            r#"<p:notes {MAIN}><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:txBody><a:bodyPr/>{paragraphs}</p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#
        )
    }

    fn mark(start: usize, end: usize) -> NoteMark {
        NoteMark {
            start,
            end,
            ..NoteMark::default()
        }
    }

    #[test]
    fn words_keep_their_bold_italic_underline_and_strike() {
        let (text, marks) = read(&page(
            r#"<a:p><a:endParaRPr/></a:p><a:p><a:r><a:t>Read </a:t></a:r><a:r><a:rPr b="1"/><a:t>slow</a:t></a:r><a:r><a:rPr b="1"/><a:t>ly</a:t></a:r><a:r><a:rPr i="1" u="sng"/><a:t> é now </a:t></a:r></a:p><a:p><a:r><a:rPr strike="sngStrike" u="none" b="0"/><a:t>Skip</a:t></a:r></a:p>"#,
        ));
        assert_eq!(text, "Read slowly é now\nSkip");
        assert_eq!(
            marks,
            [
                // Runs that look the same are one stretch.
                NoteMark {
                    bold: true,
                    ..mark(5, 11)
                },
                // The space at the line's end isn't kept, or marked.
                NoteMark {
                    italic: true,
                    underline: true,
                    ..mark(11, 17)
                },
                NoteMark {
                    strike: true,
                    ..mark(18, 22)
                },
            ]
        );
    }

    #[test]
    fn bullets_and_numbers_start_their_lines() {
        let (text, marks) = read(&page(
            r#"<a:p><a:r><a:t>Today</a:t></a:r></a:p><a:p><a:pPr><a:buChar char="§"/></a:pPr><a:r><a:t>Welcome</a:t></a:r></a:p><a:p><a:pPr lvl="1"><a:buFont typeface="Wingdings"/><a:buChar char="q"/></a:pPr><a:r><a:rPr b="1"/><a:t>Visitors</a:t></a:r></a:p><a:p><a:pPr><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:t>One</a:t></a:r></a:p><a:p><a:pPr lvl="1"><a:buAutoNum type="alphaLcParenR"/></a:pPr><a:r><a:t>Inner</a:t></a:r></a:p><a:p><a:pPr><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:t>Two</a:t></a:r></a:p><a:p><a:pPr><a:buNone/></a:pPr><a:r><a:t>Break</a:t></a:r></a:p><a:p><a:pPr><a:buAutoNum type="arabicPeriod" startAt="5"/></a:pPr><a:r><a:t>Five</a:t></a:r></a:p>"#,
        ));
        assert_eq!(
            text,
            "Today\n• Welcome\n  • Visitors\n1. One\n  a) Inner\n2. Two\nBreak\n5. Five"
        );
        // The mark starts after the bullet.
        assert_eq!(
            marks,
            [NoteMark {
                bold: true,
                ..mark(20, 28)
            }]
        );
    }

    #[test]
    fn letters_run_past_z() {
        assert_eq!(letters(1, b'a'), "a");
        assert_eq!(letters(26, b'A'), "Z");
        assert_eq!(letters(28, b'a'), "ab");
    }
}
