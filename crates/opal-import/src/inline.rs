//! Building lyric lines: text with formatting and chords, written as plain
//! strings when nothing is formatted ([`Line::from_runs`]).

use opal_model::text::{Caps, Line, MarkProperty, Marks, Run, RunBody};

/// Builds lines from text, chords and nested formatting. Formatting stays
/// open across lines, as it does in the sources.
#[derive(Default)]
pub struct LineBuilder {
    runs: Vec<Run>,
    stack: Vec<Marks>,
}

impl LineBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    fn marks(&self) -> Marks {
        let mut marks = Marks::default();
        for layer in &self.stack {
            for property in MarkProperty::ALL {
                if layer.is_set(property) {
                    marks.copy_from(layer, property);
                }
            }
        }
        marks
    }

    /// Adds text with the current formatting.
    pub fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let marks = self.marks();
        if let Some(Run {
            body: RunBody::Text(last),
            marks: last_marks,
            style: None,
            ..
        }) = self.runs.last_mut()
            && *last_marks == marks
        {
            last.push_str(text);
            return;
        }
        let mut run = Run::text(text);
        run.marks = marks;
        self.runs.push(run);
    }

    /// Adds a chord at this position.
    pub fn chord(&mut self, chord: &str) {
        let chord = chord.trim();
        if !chord.is_empty() {
            self.runs.push(Run::chord(chord));
        }
    }

    /// Opens formatting until the matching [`pop`](Self::pop).
    pub fn push(&mut self, marks: Marks) {
        self.stack.push(marks);
    }

    /// Closes the most recent formatting.
    pub fn pop(&mut self) {
        self.stack.pop();
    }

    /// Whether the line so far has no text or chords.
    pub fn is_empty(&self) -> bool {
        self.runs.iter().all(|run| match &run.body {
            RunBody::Text(text) => text.trim().is_empty(),
            RunBody::Chord(_) | RunBody::Field(_) => false,
        })
    }

    /// The line so far, with surrounding spaces trimmed. Formatting stays
    /// open for the next line.
    pub fn finish(&mut self) -> Line {
        let mut runs = std::mem::take(&mut self.runs);
        if let Some(RunBody::Text(text)) = runs.first_mut().map(|run| &mut run.body) {
            *text = text.trim_start().to_owned();
        }
        if let Some(RunBody::Text(text)) = runs.last_mut().map(|run| &mut run.body) {
            *text = text.trim_end().to_owned();
        }
        runs.retain(|run| !matches!(&run.body, RunBody::Text(text) if text.is_empty()));
        Line::from_runs(runs)
    }
}

/// Whether a line has no text or chords (a break has neither).
pub fn line_is_empty(line: &Line) -> bool {
    match line {
        Line::Text(text) => text.trim().is_empty(),
        Line::Runs(runs) => runs.is_empty(),
        Line::Break(_) => true,
    }
}

/// Removes empty lines and breaks at the start and end of a slide, and a
/// break that follows another.
pub fn trim_slide(mut lines: Vec<Line>) -> Vec<Line> {
    while lines.last().is_some_and(line_is_empty) {
        lines.pop();
    }
    let start = lines.iter().take_while(|l| line_is_empty(l)).count();
    lines.drain(..start);
    lines.dedup_by(|line, before| line.is_break() && before.is_break());
    lines
}

/// The words chord suffixes are made of, longest first where one starts
/// another.
const CHORD_WORDS: [&str; 16] = [
    "maj", "Maj", "min", "dim", "aug", "sus", "add", "m", "M", "+", "-", "°", "ø", "Δ", "#", "b",
];

/// Whether `text` reads as a chord: a root `A`–`G`, an optional sharp or
/// flat, a suffix made of the usual chord words and numbers, and an
/// optional bass note. Stricter than the model's chord reader, which
/// accepts any suffix, so that words like "Amazing" are not taken for
/// chords.
pub fn looks_like_chord(text: &str) -> bool {
    let text = text.trim();
    if matches!(text, "N.C." | "NC" | "N.C" | "n.c.") {
        return true;
    }
    let text = text
        .strip_prefix('(')
        .and_then(|t| t.strip_suffix(')'))
        .unwrap_or(text);
    let Some(rest) = strip_note(text) else {
        return false;
    };
    // A bass note after the last `/` (`D/F#`); `C6/9` keeps `6/9`.
    let mut suffix = match rest.rfind('/') {
        Some(slash) if strip_note(&rest[slash + 1..]) == Some("") => &rest[..slash],
        _ => rest,
    };
    'outer: while !suffix.is_empty() {
        for word in CHORD_WORDS {
            if let Some(rest) = suffix.strip_prefix(word) {
                suffix = rest;
                continue 'outer;
            }
        }
        let c = suffix.chars().next().unwrap_or(' ');
        if c.is_ascii_digit() || matches!(c, '(' | ')' | '/' | '♯' | '♭') {
            suffix = &suffix[c.len_utf8()..];
            continue;
        }
        return false;
    }
    true
}

/// The text after a note name (`A`–`G` with an optional accidental), or
/// `None` if `text` does not start with one.
fn strip_note(text: &str) -> Option<&str> {
    let mut chars = text.char_indices();
    let (_, first) = chars.next()?;
    if !('A'..='G').contains(&first) {
        return None;
    }
    let rest = &text[1..];
    for accidental in ["#", "b", "♯", "♭"] {
        if let Some(after) = rest.strip_prefix(accidental) {
            return Some(after);
        }
    }
    Some(rest)
}

/// Whether a line holds only chords (and bar lines), as in chord sheets
/// that put chords on the line above the lyrics.
pub fn is_chord_line(line: &str) -> bool {
    let mut chords = 0;
    for token in line.split_whitespace() {
        if looks_like_chord(token) {
            chords += 1;
        } else if !matches!(token, "|" | "||" | "-" | "/" | "%" | "x2" | "x3" | "x4") {
            return false;
        }
    }
    chords > 0
}

/// Places the chords of a chord line above `lyrics` into the line, by
/// column.
pub fn merge_chord_line(builder: &mut LineBuilder, chords: &str, lyrics: &str) {
    let mut placed: Vec<(usize, &str)> = Vec::new();
    let mut start = None;
    for (i, c) in chords.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                placed.push((column_of(chords, s), &chords[s..i]));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        placed.push((column_of(chords, s), &chords[s..]));
    }
    placed.retain(|(_, token)| looks_like_chord(token));
    let lyric: Vec<char> = lyrics.chars().collect();
    let mut next = 0;
    let mut text = String::new();
    for (column, chord) in placed {
        while next < column {
            text.push(lyric.get(next).copied().unwrap_or(' '));
            next += 1;
        }
        builder.text(&text);
        text.clear();
        builder.chord(chord);
    }
    text.extend(lyric.iter().skip(next));
    builder.text(&text);
}

fn column_of(text: &str, byte: usize) -> usize {
    text[..byte].chars().count()
}

/// A named colour as `#RRGGBB`, or a hex colour normalised to upper case.
pub fn colour(value: &str) -> Option<String> {
    let value = value.trim().trim_end_matches(';').trim();
    if let Some(hex) = value.strip_prefix('#') {
        let hex = match hex.len() {
            3 => hex.chars().flat_map(|c| [c, c]).collect(),
            6 | 8 => hex.to_owned(),
            _ => return None,
        };
        return hex
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
            .then(|| format!("#{}", hex.to_ascii_uppercase()));
    }
    let hex = match value.to_ascii_lowercase().as_str() {
        "black" => "#000000",
        "white" => "#FFFFFF",
        "red" => "#FF0000",
        "green" => "#008000",
        "lime" => "#00FF00",
        "blue" => "#0000FF",
        "yellow" => "#FFFF00",
        "orange" => "#FFA500",
        "purple" => "#800080",
        "pink" => "#FFC0CB",
        "magenta" | "fuchsia" => "#FF00FF",
        "cyan" | "aqua" => "#00FFFF",
        "grey" | "gray" => "#808080",
        "silver" => "#C0C0C0",
        "maroon" => "#800000",
        "navy" => "#000080",
        "teal" => "#008080",
        "olive" => "#808000",
        "gold" => "#FFD700",
        _ => return None,
    };
    Some(hex.to_owned())
}

/// Marks for a formatting tag known by name: the tags OpenLP offers by
/// default (also used in its OpenLyrics files), and the HTML and Pango
/// element names.
pub fn named_tag_marks(name: &str) -> Option<Marks> {
    let mut marks = Marks::default();
    let colour_mark = |c: &str| colour(c);
    match name {
        "st" | "strong" | "bold" => marks.b = Some(true),
        "it" | "em" | "i" | "italic" => marks.i = Some(true),
        "u" | "underline" => marks.u = Some(true),
        "s" | "strike" | "del" => marks.s = Some(true),
        "su" | "sup" => marks.sup = Some(true),
        "sb" | "sub" => marks.sub = Some(true),
        // In OpenLP's default set `b` is black, not bold.
        "b" => marks.color = colour_mark("black"),
        "r" => marks.color = colour_mark("red"),
        "bl" => marks.color = colour_mark("blue"),
        "y" => marks.color = colour_mark("yellow"),
        "g" => marks.color = colour_mark("green"),
        "pk" => marks.color = colour_mark("pink"),
        "o" => marks.color = colour_mark("orange"),
        "pp" => marks.color = colour_mark("purple"),
        "w" => marks.color = colour_mark("white"),
        _ => return None,
    }
    Some(marks)
}

/// Marks from a tag definition's opening HTML, such as
/// `<span style="-webkit-text-fill-color:red">` or `<strong>`. `None` when
/// nothing in it is understood.
pub fn html_marks(open: &str) -> Option<Marks> {
    let lower = open.to_ascii_lowercase();
    let mut marks = Marks::default();
    let has_element = |names: &[&str]| {
        names.iter().any(|name| {
            lower.contains(&format!("<{name}>")) || lower.contains(&format!("<{name} "))
        })
    };
    if has_element(&["strong", "b"])
        || lower.contains("font-weight:bold")
        || lower.contains("font-weight: bold")
    {
        marks.b = Some(true);
    }
    if has_element(&["em", "i"])
        || lower.contains("font-style:italic")
        || lower.contains("font-style: italic")
    {
        marks.i = Some(true);
    }
    if has_element(&["u"]) || lower.contains("underline") {
        marks.u = Some(true);
    }
    if has_element(&["s", "strike", "del"]) || lower.contains("line-through") {
        marks.s = Some(true);
    }
    if has_element(&["sup"]) {
        marks.sup = Some(true);
    }
    if has_element(&["sub"]) {
        marks.sub = Some(true);
    }
    for property in ["-webkit-text-fill-color", "color"] {
        if let Some(value) = css_value(&lower, property)
            && let Some(c) = colour(&value)
        {
            marks.color = Some(c);
            break;
        }
    }
    if let Some(value) = css_value(&lower, "background-color").and_then(|v| colour(&v)) {
        marks.highlight = Some(value);
    }
    match css_value(&lower, "text-transform").as_deref() {
        Some("uppercase") => marks.caps = Some(Caps::All),
        Some("none") => marks.caps = Some(Caps::None),
        _ => {}
    }
    if css_value(&lower, "font-variant").as_deref() == Some("small-caps") {
        marks.caps = Some(Caps::Small);
    }
    if let Some(size) = css_value(&lower, "font-size").and_then(|v| relative_size(&v)) {
        marks.size = Some(size);
    }
    // Font names keep their capitals.
    if let Some(family) = css_value(open, "font-family") {
        let first = family.split(',').next().unwrap_or("");
        let name = first.trim().trim_matches(['\'', '"']).trim();
        if !name.is_empty() {
            marks.font = Some(name.to_owned());
        }
    }
    (!marks.is_empty()).then_some(marks)
}

/// A CSS font size relative to the text around it (`1.2em`, `120%`) as a
/// factor. `None` for absolute sizes, which mean nothing on a slide of
/// another size.
fn relative_size(value: &str) -> Option<f64> {
    let (number, scale) = match value.strip_suffix("em") {
        Some(number) => (number, 1.0),
        None => (value.strip_suffix('%')?, 100.0),
    };
    let size = number.trim().parse::<f64>().ok()? / scale;
    (size.is_finite() && size > 0.0).then_some(size)
}

/// The value of a CSS property in a `style` attribute, if it is set.
fn css_value(style: &str, property: &str) -> Option<String> {
    let mut search = style;
    while let Some(at) = search.find(property) {
        let before = search[..at].chars().last();
        let after = &search[at + property.len()..];
        // `color` must not match the end of `background-color`.
        if before.is_none_or(|c| matches!(c, '"' | '\'' | ';' | ' '))
            && let Some(value) = after.trim_start().strip_prefix(':')
        {
            let end = value.find([';', '"', '\'']).unwrap_or(value.len());
            return Some(value[..end].trim().to_owned());
        }
        search = after;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chord_like_words() {
        for chord in [
            "G", "F#m", "Bb", "D/F#", "Cmaj7", "Asus4", "C6/9", "Em7b5", "N.C.", "(G)", "Gadd9",
            "A2",
        ] {
            assert!(looks_like_chord(chord), "{chord}");
        }
        for word in ["Amazing", "Grace", "Be", "Dad", "a", "x", "", "G-d's"] {
            assert!(!looks_like_chord(word), "{word}");
        }
    }

    #[test]
    fn chord_lines() {
        assert!(is_chord_line("G      C    G"));
        assert!(is_chord_line("  D/F#  |  Em7"));
        assert!(!is_chord_line("Amazing grace"));
        assert!(!is_chord_line(""));
    }

    #[test]
    fn chords_merge_by_column() {
        let mut b = LineBuilder::new();
        merge_chord_line(&mut b, "G         C       G", "Amazing grace how sweet");
        assert_eq!(
            b.finish(),
            Line::Text("[G]Amazing gr[C]ace how [G]sweet".into())
        );
        let mut b = LineBuilder::new();
        merge_chord_line(&mut b, "      D", "Hi");
        assert_eq!(b.finish(), Line::Text("Hi    [D]".into()));
    }

    #[test]
    fn nested_formatting_and_escapes() {
        let mut b = LineBuilder::new();
        b.text("a [b] ");
        b.push(named_tag_marks("st").unwrap());
        b.text("bold ");
        b.push(named_tag_marks("r").unwrap());
        b.text("red");
        b.pop();
        b.pop();
        let line = b.finish();
        let Line::Runs(runs) = line else {
            panic!("expected runs")
        };
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[2].marks.b, Some(true));
        assert_eq!(runs[2].marks.color.as_deref(), Some("#FF0000"));

        let mut b = LineBuilder::new();
        b.text("a [b] \\ ");
        b.chord("G");
        b.text("c");
        assert_eq!(b.finish(), Line::Text("a \\[b] \\\\ [G]c".into()));
    }

    #[test]
    fn html_definitions() {
        let red = html_marks("<span style=\"-webkit-text-fill-color:red\">").unwrap();
        assert_eq!(red.color.as_deref(), Some("#FF0000"));
        let bold = html_marks("<strong>").unwrap();
        assert_eq!(bold.b, Some(true));
        let bg = html_marks("<span style=\"background-color: #ff0\">").unwrap();
        assert_eq!(bg.highlight.as_deref(), Some("#FFFF00"));
        assert!(bg.color.is_none());
        assert!(html_marks("<p>").is_none());
    }
}
