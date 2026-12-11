//! Slides as text to type into, and back.
//!
//! The editor shows each slide as plain text: one line per line, chords
//! inline as `[G]` (with `\[` and `\\` for a literal `[` and `\`), as in
//! the file format's plain lines. Formatting can't be typed, so it is kept
//! to one side: when the text changes, each line keeps its formatting where
//! its characters are unchanged, and new characters take the formatting of
//! the ones before them. Lines with no formatting are written as plain
//! strings ([`Line::from_runs`]), so files stay readable.
//!
//! A [`ChordView`] changes how chords look in the text: in German or
//! neo-Latin names (typed chords are read the same way and stored in
//! English), or not at all. With chords hidden, each chord stays with the
//! character it was before while the words around it are retyped, and the
//! chords of deleted words stay where the words were.

use opal_model::text::{Segment, format_inline, parse_inline};
use opal_model::{Extra, Line, MarkProperty, Marks, Notation, Run, RunBody, StyleId};

/// How chords appear in text to edit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChordView {
    /// Chords are left out of the text (and kept in the lines).
    pub hidden: bool,
    /// The names chords are shown and typed with.
    pub notation: Notation,
}

impl ChordView {
    /// Chords shown as the file holds them.
    const fn is_plain(self) -> bool {
        !self.hidden && matches!(self.notation, Notation::English)
    }
}

/// A slide's lines as text to edit.
#[must_use]
pub fn slide_text(slide: &[Line]) -> String {
    slide_text_in(slide, ChordView::default())
}

/// A slide's lines as text to edit, with chords as `view` shows them.
#[must_use]
pub fn slide_text_in(slide: &[Line], view: ChordView) -> String {
    slide
        .iter()
        .map(|line| inline_in(line, view))
        .collect::<Vec<_>>()
        .join("\n")
}

/// An optional break as the words box shows it: one dashed mark.
pub const BREAK_LINE: &str = "┄";

/// Whether a line of the sheet is an optional break: its mark
/// ([`BREAK_LINE`]), or `[---]` as typed.
#[must_use]
pub fn is_break_line(text: &str) -> bool {
    let text = text.trim();
    text == opal_model::text::OPTIONAL_BREAK_MARKER || text == BREAK_LINE
}

/// The character a date field is written as in the text to edit: one
/// character (from the Private Use Area) for each of
/// [`opal_model::text::DATE_FORMATS`], then one for a field with no format
/// of its own. The words box shows the date in its place, shaded, and the
/// cursor and Delete treat it as the one character it is.
const FIELD_CHARS: u32 = 0xE000;

/// The character date field `format` is written as, if Opal knows it.
#[must_use]
pub fn field_char(field: &str, format: Option<&str>) -> Option<char> {
    use opal_model::text::{DATE_FIELD, DATE_FORMATS};
    if field != DATE_FIELD {
        return None;
    }
    let index = match format {
        None => DATE_FORMATS.len(),
        Some(format) => DATE_FORMATS.iter().position(|f| *f == format)?,
    };
    char::from_u32(FIELD_CHARS + u32::try_from(index).ok()?)
}

/// The date field (its format) character `c` stands for, if it is one.
#[must_use]
pub fn field_of_char(c: char) -> Option<Option<&'static str>> {
    use opal_model::text::DATE_FORMATS;
    let index = usize::try_from(u32::from(c).checked_sub(FIELD_CHARS)?).ok()?;
    match index {
        i if i < DATE_FORMATS.len() => Some(Some(DATE_FORMATS[i])),
        i if i == DATE_FORMATS.len() => Some(None),
        _ => None,
    }
}

/// Whether `text` holds a field.
fn has_field(text: &str) -> bool {
    text.chars().any(|c| field_of_char(c).is_some())
}

/// A line as text to edit: chords inline, formatting left out, and an
/// optional break as its marker line.
#[must_use]
pub fn inline(line: &Line) -> String {
    match line {
        Line::Break(_) => BREAK_LINE.to_owned(),
        Line::Text(text) => text.clone(),
        Line::Runs(runs) => units(runs).iter().map(Unit::inline).collect(),
    }
}

/// A line as text to edit, with chords as `view` shows them.
#[must_use]
pub fn inline_in(line: &Line, view: ChordView) -> String {
    if view.is_plain() || matches!(line, Line::Break(_)) {
        return inline(line);
    }
    units_of_line(line)
        .iter()
        .map(|unit| unit.inline_in(view))
        .collect()
}

/// Whether any line of the slide has a chord.
#[must_use]
pub fn has_chords(slide: &[Line]) -> bool {
    slide.iter().any(|line| !line.chords().is_empty())
}

/// Which line of words (not counting optional breaks) of `slide` byte
/// `offset` of its text, as the words box writes it, falls in.
#[must_use]
pub fn words_line_at(slide: &[Line], offset: usize, view: ChordView) -> usize {
    let mut start = 0;
    let mut words = 0;
    for line in slide {
        if offset <= start + inline_in(line, view).len() {
            return words;
        }
        start += inline_in(line, view).len() + 1;
        if !line.is_break() {
            words += 1;
        }
    }
    words.saturating_sub(1)
}

/// The formatting of the character at byte `offset` of a slide's text (as
/// [`slide_text_in`] writes it with `view`): a one-character run with its
/// style and marks, for the toolbar's marks at the cursor. At the end of a
/// line, the character before. `None` on an optional break or a chord.
#[must_use]
pub fn run_at_in(slide: &[Line], offset: usize, view: ChordView) -> Option<Run> {
    let mut start = 0;
    for line in slide {
        let text = inline_in(line, view);
        let end = start + text.len();
        if offset <= end {
            let within = offset - start;
            return match line {
                Line::Break(_) => None,
                Line::Text(_) => Some(Run::text("x")),
                Line::Runs(runs) => {
                    let mut at = 0;
                    let mut last = None;
                    for unit in units(runs) {
                        let width = unit.inline_in(view).len();
                        if let Body::Char(c) = unit.body {
                            let run = Run {
                                body: RunBody::Text(c.to_string()),
                                format: None,
                                style: unit.format.style,
                                marks: unit.format.marks.clone(),
                                extra: Extra::new(),
                            };
                            if within < at + width {
                                return Some(run);
                            }
                            last = Some(run);
                        }
                        at += width;
                    }
                    last.or_else(|| Some(Run::text("x")))
                }
            };
        }
        start = end + 1;
    }
    None
}

/// A stretch of a slide's text with formatting of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Formatted {
    /// Where it is, in bytes of the slide's text as [`slide_text_in`]
    /// writes it.
    pub range: std::ops::Range<usize>,
    /// Its style.
    pub style: Option<StyleId>,
    /// Its own marks.
    pub marks: Marks,
}

/// Where a slide's text (as [`slide_text_in`] writes it with `view`) has
/// formatting: its characters' stretches with a style or marks, in order.
/// Chords keep the words' plain look, so they are never in one.
#[must_use]
pub fn formatted_in(slide: &[Line], view: ChordView) -> Vec<Formatted> {
    let mut out: Vec<Formatted> = Vec::new();
    let mut start = 0;
    for line in slide {
        if let Line::Runs(runs) = line {
            let mut at = start;
            for unit in units(runs) {
                let width = unit.inline_in(view).len();
                let plain = unit.format.style.is_none() && unit.format.marks == Marks::default();
                let text = matches!(unit.body, Body::Char(_)) || unit.is_known_field();
                if text && !plain {
                    match out.last_mut() {
                        Some(last)
                            if last.range.end == at
                                && last.style == unit.format.style
                                && last.marks == unit.format.marks =>
                        {
                            last.range.end = at + width;
                        }
                        _ => out.push(Formatted {
                            range: at..at + width,
                            style: unit.format.style,
                            marks: unit.format.marks.clone(),
                        }),
                    }
                }
                at += width;
            }
        }
        start += inline_in(line, view).len() + 1;
    }
    out
}

/// Whether any line of the slide has formatting.
#[must_use]
pub fn is_formatted(slide: &[Line]) -> bool {
    slide.iter().any(|line| matches!(line, Line::Runs(_)))
}

/// The slide after its text was changed to `text`. Lines whose text did not
/// change are kept exactly; changed lines keep the formatting of their
/// unchanged characters.
#[must_use]
pub fn apply_text(old: &[Line], text: &str) -> Vec<Line> {
    apply_text_in(old, text, ChordView::default())
}

/// As [`apply_text`], for text written with `view`. With chords hidden,
/// every chord is kept: with the character it was before, or where the
/// words it was over were deleted, even when lines are joined or split.
#[must_use]
pub fn apply_text_in(old: &[Line], text: &str, view: ChordView) -> Vec<Line> {
    let new: Vec<&str> = text.split('\n').collect();
    let old_text: Vec<String> = old.iter().map(|line| inline_in(line, view)).collect();
    let prefix = old_text
        .iter()
        .zip(&new)
        .take_while(|(old, new)| old.as_str() == **new)
        .count();
    let suffix = old_text[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(old, new)| old.as_str() == **new)
        .count();
    let old_middle = &old[prefix..old.len() - suffix];
    let new_middle = &new[prefix..new.len() - suffix];
    let is_marker = is_break_line;

    let mut lines: Vec<Line> = old[..prefix].to_vec();
    let has_break = old_middle.iter().any(Line::is_optional_break)
        || new_middle.iter().any(|text| is_marker(text));
    if view.hidden && !old_middle.is_empty() && !has_break {
        // The changed lines as one stretch, so chords survive lines being
        // joined or split.
        let mut before = Vec::new();
        for (index, line) in old_middle.iter().enumerate() {
            if index > 0 {
                before.push(Unit::newline());
            }
            before.extend(units_of_line(line));
        }
        let typed = units_of_text_in(&new_middle.join("\n"), view);
        let retyped = retype_units(&before, &typed, view);
        lines.extend(
            retyped
                .split(|unit| unit.body == Body::Char('\n'))
                .map(|units| Line::from_runs(runs_from(units))),
        );
    } else {
        for (index, text) in new_middle.iter().enumerate() {
            lines.push(match old_middle.get(index) {
                _ if is_marker(text) => Line::optional_break(),
                Some(before) => retyped(before, text, view),
                None if view.is_plain() && !has_field(text) => Line::Text((*text).to_owned()),
                None => Line::from_runs(runs_from(&units_of_text_in(text, view))),
            });
        }
    }
    lines.extend_from_slice(&old[old.len() - suffix..]);
    lines
}

/// `before` with its text changed to `text` (written with `view`).
fn retyped(before: &Line, text: &str, view: ChordView) -> Line {
    if view.is_plain() && !matches!(before, Line::Runs(_)) && !has_field(text) {
        // A plain line stays exactly as typed.
        return Line::Text(text.to_owned());
    }
    let old = units_of_line(before);
    let typed = units_of_text_in(text, view);
    Line::from_runs(runs_from(&retype_units(&old, &typed, view)))
}

/// `old` changed to `typed`: characters and chords that are unchanged at
/// the start and end keep their formatting, and new characters take the
/// formatting of the character before them (or after them, at the start).
/// With chords hidden, only characters are compared, each chord stays with
/// the character after it, and the chords of deleted characters are kept
/// where those characters were.
fn retype_units(old: &[Unit], typed: &[Unit], view: ChordView) -> Vec<Unit> {
    if view.hidden
        && let Some(retyped) = retype_hidden(old, typed)
    {
        return retyped;
    }
    // The units compared: with chords hidden, only characters.
    let compared: Vec<usize> = (0..old.len())
        .filter(|&i| {
            !(old[i].is_unknown_field() || view.hidden && matches!(old[i].body, Body::Chord(_)))
        })
        .collect();
    let same = |old: &Unit, new: &Unit| match (&old.body, &new.body) {
        (Body::Char(a), Body::Char(b)) => a == b,
        (Body::Field { .. }, Body::Field { .. }) => old.body == new.body,
        (Body::Chord(_), Body::Chord(_)) => old.inline_in(view) == new.inline_in(view),
        _ => false,
    };
    let prefix = compared
        .iter()
        .zip(typed)
        .take_while(|(i, new)| same(&old[**i], new))
        .count();
    let suffix = compared[prefix..]
        .iter()
        .rev()
        .zip(typed[prefix..].iter().rev())
        .take_while(|(i, new)| same(&old[**i], new))
        .count();
    // Where the kept start ends and the kept end begins, in `old`. Chords
    // before the first kept character at the end stay with it.
    let cut = match prefix {
        0 => 0,
        p => compared[p - 1] + 1,
    };
    let resume = match compared.len() - suffix {
        n if n == prefix => cut,
        n => compared[n - 1] + 1,
    };
    // New characters take the formatting of the character before them, or
    // after them at the start of the line.
    let inherited = old[..cut]
        .iter()
        .rev()
        .chain(old[cut..].iter())
        .find(|unit| matches!(unit.body, Body::Char(c) if c != '\n'))
        .map_or_default(|unit| unit.format.clone());
    let mut result: Vec<Unit> = old[..cut].to_vec();
    if view.hidden {
        // The chords of the words that were replaced.
        result.extend(
            old[cut..resume]
                .iter()
                .filter(|unit| matches!(unit.body, Body::Chord(_)) || unit.is_unknown_field())
                .cloned(),
        );
    }
    for unit in &typed[prefix..typed.len() - suffix] {
        result.push(Unit {
            body: unit.body.clone(),
            format: match unit.body {
                Body::Char(_) | Body::Field { .. } => inherited.clone(),
                Body::Chord(_) => Format::default(),
            },
        });
    }
    result.extend_from_slice(&old[resume..]);
    result
}

/// `old` (characters and hidden chords) changed to `typed`, matching the
/// characters the two have in common (their longest common subsequence),
/// so changes in several places at once (a paste, a find and replace)
/// keep each chord with its character. A chord whose character was
/// deleted stays where the character was, before anything typed there.
/// `None` when the text is too long to compare this way.
fn retype_hidden(old: &[Unit], typed: &[Unit]) -> Option<Vec<Unit>> {
    let chars: Vec<usize> = (0..old.len())
        .filter(|&i| matches!(old[i].body, Body::Char(_)) || old[i].is_known_field())
        .collect();
    let (n, m) = (chars.len(), typed.len());
    if n.saturating_mul(m) > 4_000_000 {
        return None;
    }
    // `table[i][j]`: the longest common run of chars[i..] and typed[j..].
    let width = m + 1;
    let mut table = vec![0_u32; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i * width + j] = if old[chars[i]].body == typed[j].body {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            };
        }
    }
    let mut result = Vec::with_capacity(old.len() + m);
    let mut format = chars
        .first()
        .map_or_else(Format::default, |&i| old[i].format.clone());
    // The next old unit not yet written.
    let mut next = 0;
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        let keep = i < n && j < m && old[chars[i]].body == typed[j].body;
        // Delete before inserting, so a replaced word's chord comes first.
        let delete =
            !keep && i < n && (j == m || table[(i + 1) * width + j] >= table[i * width + j + 1]);
        if keep || delete {
            // The chords before this character, then (if kept) the
            // character itself.
            let at = chars[i];
            result.extend(old[next..at].iter().cloned());
            format.clone_from(&old[at].format);
            if keep {
                result.push(old[at].clone());
                j += 1;
            }
            next = at + 1;
            i += 1;
        } else {
            let unit = &typed[j];
            result.push(Unit {
                body: unit.body.clone(),
                format: match unit.body {
                    Body::Char(_) | Body::Field { .. } => format.clone(),
                    Body::Chord(_) => Format::default(),
                },
            });
            j += 1;
        }
    }
    // Chords after the last character.
    result.extend(old[next..].iter().cloned());
    Some(result)
}

/// A change of formatting.
#[derive(Debug, Clone, PartialEq)]
pub enum FormatChange {
    /// Turns an on/off mark on, or off if every character already has it.
    Toggle(MarkProperty),
    /// Applies a reusable style, or removes it.
    Style(Option<StyleId>),
    /// Turns all caps or small caps on, or off if every character already
    /// has it.
    Caps(opal_model::text::Caps),
    /// Removes formatting.
    Clear,
    /// Sets a mark that has a value (colour, highlight, size or font), or
    /// with `None` leaves it to the style and theme.
    Value(MarkValue),
}

/// A mark that has a value, and the value.
#[derive(Debug, Clone, PartialEq)]
pub enum MarkValue {
    /// Text colour, `#RRGGBB` or `#RRGGBBAA`.
    Colour(Option<String>),
    /// The colour behind the text.
    Highlight(Option<String>),
    /// Size relative to the placeholder's: `1.0` is the same size.
    Size(Option<f64>),
    /// A font family.
    Font(Option<String>),
}

/// The slide with `change` applied to the text between byte offsets
/// `anchor` and `cursor` of its [`slide_text`]. With nothing selected
/// (`anchor == cursor`), the change applies to the whole line the cursor is
/// on.
#[must_use]
pub fn format_slide(
    slide: &[Line],
    anchor: usize,
    cursor: usize,
    change: &FormatChange,
) -> Vec<Line> {
    format_slide_in(slide, anchor, cursor, change, ChordView::default())
}

/// As [`format_slide`], with offsets in the text `view` writes.
#[must_use]
pub fn format_slide_in(
    slide: &[Line],
    anchor: usize,
    cursor: usize,
    change: &FormatChange,
    view: ChordView,
) -> Vec<Line> {
    let (start, end) = (anchor.min(cursor), anchor.max(cursor));
    let texts: Vec<String> = slide.iter().map(|line| inline_in(line, view)).collect();
    // Each line's byte range in the slide's text.
    let mut ranges = Vec::with_capacity(texts.len());
    let mut offset = 0;
    for text in &texts {
        ranges.push((offset, offset + text.len()));
        offset += text.len() + 1;
    }

    let mut units_per_line: Vec<(usize, Vec<Unit>, Vec<bool>)> = Vec::new();
    for (index, (line, &(from, to))) in slide.iter().zip(&ranges).enumerate() {
        let (a, b) = if start == end {
            if start < from || start > to {
                continue;
            }
            (0, to - from)
        } else {
            if end <= from || start >= to {
                continue;
            }
            (start.max(from) - from, end.min(to) - from)
        };
        let units = units(&line.to_runs());
        let mut chosen = Vec::with_capacity(units.len());
        let mut at = 0;
        for unit in &units {
            let width = unit.inline_in(view).len();
            let text = matches!(unit.body, Body::Char(_)) || unit.is_known_field();
            chosen.push(text && at < b && at + width > a);
            at += width;
        }
        units_per_line.push((index, units, chosen));
    }

    // A toggle turns the mark off only if every chosen character has it.
    let turn_on = match change {
        FormatChange::Toggle(property) => !units_per_line.iter().all(|(_, units, chosen)| {
            units
                .iter()
                .zip(chosen)
                .filter(|(_, chosen)| **chosen)
                .all(|(unit, _)| get_flag(&unit.format.marks, *property) == Some(true))
        }),
        FormatChange::Caps(caps) => !units_per_line.iter().all(|(_, units, chosen)| {
            units
                .iter()
                .zip(chosen)
                .filter(|(_, chosen)| **chosen)
                .all(|(unit, _)| unit.format.marks.caps.as_ref() == Some(caps))
        }),
        _ => true,
    };

    let mut lines = slide.to_vec();
    for (index, mut units, chosen) in units_per_line {
        for (unit, chosen) in units.iter_mut().zip(chosen) {
            if !chosen {
                continue;
            }
            match change {
                FormatChange::Toggle(property) => {
                    set_flag(&mut unit.format.marks, *property, turn_on.then_some(true));
                }
                FormatChange::Style(style) => unit.format.style.clone_from(style),
                FormatChange::Caps(caps) => {
                    unit.format.marks.caps = turn_on.then(|| caps.clone());
                }
                FormatChange::Clear => {
                    unit.format.marks = Marks::default();
                    unit.format.style = None;
                }
                FormatChange::Value(value) => {
                    let marks = &mut unit.format.marks;
                    match value {
                        MarkValue::Colour(colour) => marks.color.clone_from(colour),
                        MarkValue::Highlight(colour) => marks.highlight.clone_from(colour),
                        MarkValue::Size(size) => marks.size = *size,
                        MarkValue::Font(font) => marks.font.clone_from(font),
                    }
                }
            }
        }
        lines[index] = Line::from_runs(runs_from(&units));
    }
    lines
}

/// An on/off mark.
#[must_use]
pub const fn get_flag(marks: &Marks, property: MarkProperty) -> Option<bool> {
    match property {
        MarkProperty::Bold => marks.b,
        MarkProperty::Italic => marks.i,
        MarkProperty::Underline => marks.u,
        MarkProperty::Strikethrough => marks.s,
        MarkProperty::Superscript => marks.sup,
        MarkProperty::Subscript => marks.sub,
        MarkProperty::Caps
        | MarkProperty::Weight
        | MarkProperty::LetterSpacing
        | MarkProperty::LineHeight
        | MarkProperty::Color
        | MarkProperty::Highlight
        | MarkProperty::Size
        | MarkProperty::Font => None,
    }
}

/// Sets an on/off mark; other properties are left alone.
pub const fn set_flag(marks: &mut Marks, property: MarkProperty, value: Option<bool>) {
    match property {
        MarkProperty::Bold => marks.b = value,
        MarkProperty::Italic => marks.i = value,
        MarkProperty::Underline => marks.u = value,
        MarkProperty::Strikethrough => marks.s = value,
        MarkProperty::Superscript => marks.sup = value,
        MarkProperty::Subscript => marks.sub = value,
        MarkProperty::Caps
        | MarkProperty::Weight
        | MarkProperty::LetterSpacing
        | MarkProperty::LineHeight
        | MarkProperty::Color
        | MarkProperty::Highlight
        | MarkProperty::Size
        | MarkProperty::Font => {}
    }
}

/// What a character or chord carries besides itself.
#[derive(Debug, Clone, Default, PartialEq)]
struct Format {
    style: Option<StyleId>,
    marks: Marks,
    extra: Extra,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Body {
    Char(char),
    Chord(String),
    /// A field, such as the service's date: written in the text to edit as
    /// one character ([`field_char`]) when Opal knows it, and otherwise
    /// not written there and kept where it is when the words around it
    /// change.
    Field {
        field: String,
        format: Option<String>,
    },
}

/// One character, or one chord, of a line.
#[derive(Debug, Clone, PartialEq)]
struct Unit {
    body: Body,
    format: Format,
}

impl Unit {
    /// How it is written in the text to edit.
    fn inline(&self) -> String {
        match &self.body {
            Body::Char(c) => {
                let text = c.to_string();
                format_inline(&[Segment::Text(text.as_str().into())])
            }
            Body::Chord(chord) => format_inline(&[Segment::Chord(chord)]),
            Body::Field { field, format } => {
                field_char(field, format.as_deref()).map_or_default(String::from)
            }
        }
    }

    /// A field written in the text to edit.
    fn is_known_field(&self) -> bool {
        matches!(&self.body, Body::Field { field, format } if field_char(field, format.as_deref()).is_some())
    }

    /// A field the text to edit leaves out.
    fn is_unknown_field(&self) -> bool {
        matches!(self.body, Body::Field { .. }) && !self.is_known_field()
    }

    /// How it is written in the text to edit, with chords as `view` shows
    /// them.
    fn inline_in(&self, view: ChordView) -> String {
        match &self.body {
            Body::Chord(_) if view.hidden => String::new(),
            Body::Chord(chord) => format_inline(&[Segment::Chord(&view.notation.show(chord))]),
            Body::Char(_) | Body::Field { .. } => self.inline(),
        }
    }

    /// A line break, joining lines retyped together.
    fn newline() -> Self {
        Self {
            body: Body::Char('\n'),
            format: Format::default(),
        }
    }
}

/// A line's characters and chords. An optional break has none.
fn units_of_line(line: &Line) -> Vec<Unit> {
    match line {
        Line::Break(_) => Vec::new(),
        Line::Text(text) => units_of_text(text),
        Line::Runs(runs) => units(runs),
    }
}

/// Typed text's characters and chords, chords read with `view`'s notation
/// and kept as the file writes them.
fn units_of_text_in(text: &str, view: ChordView) -> Vec<Unit> {
    let mut units = units_of_text(text);
    for unit in &mut units {
        if let Body::Chord(chord) = &mut unit.body {
            *chord = view.notation.read(chord);
        }
    }
    units
}

fn units(runs: &[Run]) -> Vec<Unit> {
    let mut units = Vec::new();
    for run in runs {
        let format = Format {
            style: run.style,
            marks: run.marks.clone(),
            extra: run.extra.clone(),
        };
        match &run.body {
            RunBody::Text(text) => units.extend(text.chars().map(|c| Unit {
                body: Body::Char(c),
                format: format.clone(),
            })),
            RunBody::Chord(chord) => units.push(Unit {
                body: Body::Chord(chord.clone()),
                format,
            }),
            RunBody::Field(field) => units.push(Unit {
                body: Body::Field {
                    field: field.clone(),
                    format: run.format.clone(),
                },
                format,
            }),
        }
    }
    units
}

fn units_of_text(text: &str) -> Vec<Unit> {
    let mut units = Vec::new();
    for segment in parse_inline(text) {
        match segment {
            Segment::Text(text) => units.extend(text.chars().map(|c| Unit {
                body: match field_of_char(c) {
                    Some(format) => Body::Field {
                        field: opal_model::text::DATE_FIELD.to_owned(),
                        format: format.map(str::to_owned),
                    },
                    None => Body::Char(c),
                },
                format: Format::default(),
            })),
            Segment::Chord(chord) => units.push(Unit {
                body: Body::Chord(chord.to_owned()),
                format: Format::default(),
            }),
        }
    }
    units
}

/// Runs for `units`: neighbouring characters with the same formatting
/// share a run.
fn runs_from(units: &[Unit]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for unit in units {
        match &unit.body {
            Body::Char(c) => {
                if let Some(last) = runs.last_mut()
                    && let RunBody::Text(text) = &mut last.body
                    && last.format.is_none()
                    && last.style == unit.format.style
                    && last.marks == unit.format.marks
                    && last.extra == unit.format.extra
                {
                    text.push(*c);
                    continue;
                }
                runs.push(Run {
                    body: RunBody::Text(c.to_string()),
                    format: None,
                    style: unit.format.style,
                    marks: unit.format.marks.clone(),
                    extra: unit.format.extra.clone(),
                });
            }
            Body::Chord(chord) => runs.push(Run {
                body: RunBody::Chord(chord.clone()),
                format: None,
                style: unit.format.style,
                marks: unit.format.marks.clone(),
                extra: unit.format.extra.clone(),
            }),
            Body::Field { field, format } => runs.push(Run {
                body: RunBody::Field(field.clone()),
                format: format.clone(),
                style: unit.format.style,
                marks: unit.format.marks.clone(),
                extra: unit.format.extra.clone(),
            }),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_breaks_are_marker_lines() {
        let slide = vec![
            Line::Text("One".into()),
            Line::optional_break(),
            Line::Text("Two".into()),
        ];
        assert_eq!(slide_text(&slide), "One\n┄\nTwo");
        assert_eq!(
            apply_text(&slide, "One\n[---]\nTwo!")[1],
            Line::optional_break()
        );
        let typed = apply_text(&[Line::Text("One".into())], "One\n[---]\nThree");
        assert!(typed[1].is_optional_break());
    }

    fn bold(text: &str) -> Run {
        Run {
            marks: Marks {
                b: Some(true),
                ..Marks::default()
            },
            ..Run::text(text)
        }
    }

    #[test]
    fn plain_lines_stay_as_typed() {
        let slide = vec![
            Line::Text("Amazing [G]grace".into()),
            Line::Text("How sweet".into()),
        ];
        assert_eq!(slide_text(&slide), "Amazing [G]grace\nHow sweet");
        let changed = apply_text(&slide, "Amazing [G]grace\nHow sweet the sound\nThat saved");
        assert_eq!(
            changed,
            vec![
                Line::Text("Amazing [G]grace".into()),
                Line::Text("How sweet the sound".into()),
                Line::Text("That saved".into()),
            ]
        );
        assert_eq!(apply_text(&slide, ""), vec![Line::Text(String::new())]);
    }

    #[test]
    fn unchanged_lines_keep_their_formatting_when_lines_are_added() {
        let formatted = Line::Runs(vec![Run::text("That "), bold("saved"), Run::text(" me")]);
        let slide = vec![Line::Text("One".into()), formatted.clone()];
        let changed = apply_text(&slide, "Zero\nOne\nThat saved me");
        assert_eq!(
            changed,
            vec![
                Line::Text("Zero".into()),
                Line::Text("One".into()),
                formatted
            ]
        );
    }

    #[test]
    fn typing_in_a_formatted_line_keeps_its_formatting() {
        let slide = vec![Line::Runs(vec![
            Run::text("That "),
            bold("saved"),
            Run::chord("D"),
            Run::text(" me"),
        ])];
        assert_eq!(slide_text(&slide), "That saved[D] me");
        // Typing inside the bold word makes the new letters bold.
        let changed = apply_text(&slide, "That savvved[D] me");
        assert_eq!(
            changed,
            vec![Line::Runs(vec![
                Run::text("That "),
                bold("savvved"),
                Run::chord("D"),
                Run::text(" me"),
            ])]
        );
        // Deleting the bold word leaves a plain string.
        let changed = apply_text(&slide, "That [D] me");
        assert_eq!(changed, vec![Line::Text("That [D] me".into())]);
    }

    #[test]
    fn formatted_stretches_are_found_in_the_text() {
        let slide = vec![
            Line::Text("Plain [C]words".into()),
            Line::Runs(vec![
                Run::text("Some "),
                bold("bold[x"),
                Run::chord("D"),
                bold("ed"),
                Run::text(" end"),
            ]),
        ];
        let text = slide_text(&slide);
        assert_eq!(text, "Plain [C]words\nSome bold\\[x[D]ed end");
        let found = formatted_in(&slide, ChordView::default());
        let shown: Vec<&str> = found.iter().map(|f| &text[f.range.clone()]).collect();
        // The chord between the bold letters is left out.
        assert_eq!(shown, ["bold\\[x", "ed"]);
        assert_eq!(found[0].marks.b, Some(true));
        // With chords hidden, the bold letters meet.
        let hidden = slide_text_in(&slide, HIDDEN);
        let found = formatted_in(&slide, HIDDEN);
        let shown: Vec<&str> = found.iter().map(|f| &hidden[f.range.clone()]).collect();
        assert_eq!(shown, ["bold\\[xed"]);
    }

    #[test]
    fn escapes_count_as_one_character() {
        let slide = vec![Line::Runs(vec![bold("a[b"), Run::text("\\c")])];
        assert_eq!(slide_text(&slide), "a\\[b\\\\c");
        let changed = apply_text(&slide, "a\\[bX\\\\c");
        assert_eq!(
            changed,
            vec![Line::Runs(vec![bold("a[bX"), Run::text("\\c")])]
        );
    }

    #[test]
    fn formatting_a_selection() {
        let slide = vec![
            Line::Text("Amazing grace".into()),
            Line::Text("How sweet".into()),
        ];
        // "grace" is bytes 8..13.
        let bolded = format_slide(&slide, 8, 13, &FormatChange::Toggle(MarkProperty::Bold));
        assert_eq!(
            bolded[0],
            Line::Runs(vec![Run::text("Amazing "), bold("grace")])
        );
        assert_eq!(bolded[1], slide[1]);
        // Toggling again turns it off, and the line is plain again.
        let plain = format_slide(&bolded, 13, 8, &FormatChange::Toggle(MarkProperty::Bold));
        assert_eq!(plain, slide);
    }

    #[test]
    fn caps_turn_on_and_off_and_small_caps_replace_all_caps() {
        use opal_model::text::Caps;
        let slide = vec![Line::Text("Amazing grace".into())];
        let all = format_slide(&slide, 8, 13, &FormatChange::Caps(Caps::All));
        let Line::Runs(runs) = &all[0] else {
            panic!("formatted line")
        };
        assert_eq!(runs[1].marks.caps, Some(Caps::All));
        // Small caps over all caps replaces it.
        let small = format_slide(&all, 8, 13, &FormatChange::Caps(Caps::Small));
        let Line::Runs(runs) = &small[0] else {
            panic!("formatted line")
        };
        assert_eq!(runs[1].marks.caps, Some(Caps::Small));
        // Small caps again turns it off.
        assert_eq!(
            format_slide(&small, 8, 13, &FormatChange::Caps(Caps::Small)),
            slide
        );
        // The toolbar finds the run under the cursor.
        assert_eq!(
            run_at_in(&small, 10, ChordView::default())
                .unwrap()
                .marks
                .caps,
            Some(Caps::Small)
        );
        assert_eq!(
            run_at_in(&small, 2, ChordView::default())
                .unwrap()
                .marks
                .caps,
            None
        );
    }

    #[test]
    fn formatting_with_no_selection_covers_the_line() {
        let slide = vec![Line::Text("One".into()), Line::Text("Two [G]three".into())];
        // The cursor is on the second line (it starts at byte 4).
        let styled = format_slide(
            &slide,
            6,
            6,
            &FormatChange::Style(Some(
                StyleId::parse("0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11").unwrap(),
            )),
        );
        assert_eq!(styled[0], slide[0]);
        let Line::Runs(runs) = &styled[1] else {
            panic!("formatted: {styled:?}");
        };
        assert_eq!(runs.len(), 3);
        assert!(runs[0].style.is_some());
        assert_eq!(runs[1].body, RunBody::Chord("G".into()));
        assert!(runs[1].style.is_none(), "chords keep their own formatting");
        let cleared = format_slide(&styled, 4, 16, &FormatChange::Clear);
        assert_eq!(cleared, slide);
    }

    #[test]
    fn a_selection_across_lines() {
        let slide = vec![Line::Text("ab".into()), Line::Text("cd".into())];
        // From "b" to "c".
        let italic = format_slide(&slide, 1, 4, &FormatChange::Toggle(MarkProperty::Italic));
        let i = |text: &str| Run {
            marks: Marks {
                i: Some(true),
                ..Marks::default()
            },
            ..Run::text(text)
        };
        assert_eq!(
            italic,
            vec![
                Line::Runs(vec![Run::text("a"), i("b")]),
                Line::Runs(vec![i("c"), Run::text("d")]),
            ]
        );
    }

    const HIDDEN: ChordView = ChordView {
        hidden: true,
        notation: Notation::English,
    };

    fn chords(slide: &[Line]) -> Vec<String> {
        slide
            .iter()
            .flat_map(Line::chords)
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn hidden_chords_are_left_out_of_the_text() {
        let slide = vec![
            Line::Text("Amazing [G]grace, how [C]sweet the [G]sound".into()),
            Line::Runs(vec![
                Run::text("That "),
                bold("saved"),
                Run::chord("D"),
                Run::text(" a wretch"),
            ]),
        ];
        assert_eq!(
            slide_text_in(&slide, HIDDEN),
            "Amazing grace, how sweet the sound\nThat saved a wretch"
        );
        // Nothing typed: nothing changes.
        let text = slide_text_in(&slide, HIDDEN);
        assert_eq!(apply_text_in(&slide, &text, HIDDEN), slide);
    }

    #[test]
    fn hidden_chords_stay_with_their_words_as_others_are_typed() {
        let slide = vec![Line::Text(
            "Amazing [G]grace, how [C]sweet the [G]sound".into(),
        )];
        // A word added before a chord, one changed after it.
        let typed = apply_text_in(
            &slide,
            "Oh amazing grace, how sweet the lovely sound",
            HIDDEN,
        );
        assert_eq!(
            typed,
            vec![Line::Text(
                "Oh amazing [G]grace, how [C]sweet the lovely [G]sound".into()
            )]
        );
        // A word replaced keeps its chord where it was.
        let typed = apply_text_in(&slide, "Amazing love, how sweet the sound", HIDDEN);
        assert_eq!(chords(&typed), ["G", "C", "G"]);
        assert_eq!(
            typed,
            vec![Line::Text(
                "Amazing [G]love, how [C]sweet the [G]sound".into()
            )]
        );
        // Every word deleted: the chords are still there.
        let typed = apply_text_in(&slide, "", HIDDEN);
        assert_eq!(chords(&typed), ["G", "C", "G"]);
    }

    #[test]
    fn hidden_chords_survive_lines_being_joined_and_split() {
        let slide = vec![
            Line::Text("[G]One line".into()),
            Line::Text("[D]Two line".into()),
            Line::Text("[C]Three".into()),
        ];
        let joined = apply_text_in(&slide, "One line Two line\nThree", HIDDEN);
        assert_eq!(
            joined,
            vec![
                Line::Text("[G]One line [D]Two line".into()),
                Line::Text("[C]Three".into()),
            ]
        );
        let split = apply_text_in(&joined, "One line\nTwo line\nThree", HIDDEN);
        assert_eq!(split, slide);
        // Formatting is kept too.
        let formatted = vec![Line::Runs(vec![
            bold("Bold"),
            Run::chord("A"),
            Run::text(" me"),
        ])];
        let typed = apply_text_in(&formatted, "Bold me now", HIDDEN);
        assert_eq!(
            typed,
            vec![Line::Runs(vec![
                bold("Bold"),
                Run::chord("A"),
                Run::text(" me now")
            ])]
        );
    }

    #[test]
    fn chords_show_and_read_in_a_notation() {
        let german = ChordView {
            hidden: false,
            notation: Notation::German,
        };
        let slide = vec![Line::Text("[Bm]Naught be [Bb/D]all".into())];
        assert_eq!(slide_text_in(&slide, german), "[Hm]Naught be [B/D]all");
        // Unchanged text keeps the line exactly.
        assert_eq!(
            apply_text_in(&slide, "[Hm]Naught be [B/D]all", german),
            slide
        );
        // Typed chords are stored in English.
        let typed = apply_text_in(&slide, "[Hm]Naught be [B/D]all [H7]else", german);
        assert_eq!(chords(&typed), ["Bm", "Bb/D", "B7"]);
        let latin = ChordView {
            hidden: false,
            notation: Notation::NeoLatin,
        };
        assert_eq!(slide_text_in(&slide, latin), "[Sim]Naught be [Sib/Re]all");
        let typed = apply_text_in(&[], "[Sol]Be thou [Re/Fa#]my", latin);
        assert_eq!(chords(&typed), ["G", "D/F#"]);
    }

    #[test]
    fn formatting_offsets_follow_the_view() {
        let slide = vec![Line::Text("[G]Amazing grace".into())];
        // "grace" in the text with chords hidden.
        let bolded = format_slide_in(
            &slide,
            8,
            13,
            &FormatChange::Toggle(MarkProperty::Bold),
            HIDDEN,
        );
        assert_eq!(
            bolded,
            vec![Line::Runs(vec![
                Run::chord("G"),
                Run::text("Amazing "),
                bold("grace")
            ])]
        );
        assert_eq!(run_at_in(&bolded, 9, HIDDEN), Some(bold("r")));
    }

    #[test]
    fn values_are_set_on_the_selection_only() {
        let slide = vec![Line::Text("Amazing grace".to_owned())];
        let red = format_slide(
            &slide,
            8,
            13,
            &FormatChange::Value(MarkValue::Colour(Some("#ff0000".to_owned()))),
        );
        let runs = red[0].to_runs();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].marks.color, None);
        assert_eq!(runs[1].marks.color.as_deref(), Some("#ff0000"));
        let big = format_slide(
            &red,
            8,
            13,
            &FormatChange::Value(MarkValue::Size(Some(1.5))),
        );
        assert_eq!(big[0].to_runs()[1].marks.size, Some(1.5));
        let back = format_slide(&big, 8, 13, &FormatChange::Value(MarkValue::Colour(None)));
        assert_eq!(back[0].to_runs()[1].marks.color, None);
        assert_eq!(back[0].to_runs()[1].marks.size, Some(1.5));
    }

    #[test]
    fn a_date_is_one_character_to_edit() {
        let date = field_char("date", Some("short")).unwrap();
        let line = Line::from_runs(vec![
            Run::text("Today is "),
            Run {
                marks: Marks {
                    b: Some(true),
                    ..Marks::default()
                },
                ..Run::field("date", Some("short".into()))
            },
        ]);
        let text = slide_text(std::slice::from_ref(&line));
        assert_eq!(text, format!("Today is {date}"));
        // Typing around it keeps it, with its formatting.
        let typed = apply_text(std::slice::from_ref(&line), &format!("Today was {date}"));
        let runs = typed[0].to_runs();
        assert_eq!(runs[1].body, RunBody::Field("date".into()));
        assert_eq!(runs[1].format.as_deref(), Some("short"));
        assert_eq!(runs[1].marks.b, Some(true));
        // Deleting its character deletes it.
        let gone = apply_text(std::slice::from_ref(&line), "Today is ");
        assert_eq!(gone[0], Line::Text("Today is ".into()));
        // Typed into a plain line, it becomes a field.
        let added = apply_text(&[Line::Text("On ".into())], &format!("On {date}"));
        assert_eq!(added[0].to_runs()[1].body, RunBody::Field("date".into()));
        // A field Opal doesn't know stays out of the text.
        let odd = Line::from_runs(vec![Run::text("A"), Run::field("weather", None)]);
        assert_eq!(slide_text(std::slice::from_ref(&odd)), "A");
        assert_eq!(
            apply_text(std::slice::from_ref(&odd), "AB")[0]
                .to_runs()
                .len(),
            2
        );
    }

    #[test]
    fn field_characters_read_back() {
        for format in opal_model::text::DATE_FORMATS
            .iter()
            .map(|f| Some(*f))
            .chain([None])
        {
            let c = field_char("date", format).unwrap();
            assert_eq!(field_of_char(c), Some(format));
        }
        assert_eq!(field_of_char('a'), None);
        assert_eq!(field_char("date", Some("lunar")), None);
    }
}
