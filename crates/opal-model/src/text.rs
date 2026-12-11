//! Lyric lines: plain strings with inline chords, or lists of formatted runs.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::StyleId;
use crate::music::Transposition;
use crate::names::named_enum;

/// One line of a slide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Line {
    /// Plain text with ChordPro-style inline chords: `Amazing [G]grace`.
    /// `\[` is a literal `[` and `\\` a literal `\`; any other `\` is
    /// itself.
    Text(String),
    /// Formatted runs. Never empty in a valid file.
    Runs(Vec<Run>),
    /// Not a line but a place the slide may be split, written
    /// `{"break": "optional"}`: used only when the slide's text does not fit
    /// its box. Breaks between slides (separate slides) are always kept.
    Break(SlideBreak),
}

/// A break inside a slide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlideBreak {
    /// What kind of break.
    #[serde(rename = "break")]
    pub kind: BreakKind,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

named_enum! {
    /// What kind of [`SlideBreak`].
    pub enum BreakKind {
        /// Split here only if the slide's text does not fit.
        Optional = "optional",
    }
}

/// How editors and importers write an optional break as a line of a lyric
/// sheet. In
/// files it is `{"break": "optional"}`.
pub const OPTIONAL_BREAK_MARKER: &str = "[---]";

/// A piece of a line, with formatting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// Text, a chord at this position, or a field.
    #[serde(flatten)]
    pub body: RunBody,
    /// How a field is written (see [`FieldValues`]); only for fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// A reusable style applied to the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<StyleId>,
    /// Formatting applied directly to the run. It wins over the style's.
    #[serde(flatten)]
    pub marks: Marks,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

/// What a run holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunBody {
    /// Text.
    Text(String),
    /// A chord at this position, such as `D/F#`.
    Chord(String),
    /// A value Opal fills in when the slide is shown: `date`, the date of
    /// the service. Written as the run's `field`, with its `format`.
    Field(String),
}

impl Run {
    /// An unformatted text run.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            body: RunBody::Text(text.into()),
            format: None,
            style: None,
            marks: Marks::default(),
            extra: Extra::new(),
        }
    }

    /// A chord run.
    #[must_use]
    pub fn chord(chord: impl Into<String>) -> Self {
        Self {
            body: RunBody::Chord(chord.into()),
            ..Self::text("")
        }
    }

    /// A field run, such as the service's date in `format`.
    #[must_use]
    pub fn field(field: impl Into<String>, format: Option<String>) -> Self {
        Self {
            body: RunBody::Field(field.into()),
            format,
            ..Self::text("")
        }
    }

    /// Whether the run has no style, marks or unknown fields, so it could be
    /// written as part of a plain [`Line::Text`]. A field never is.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        self.style.is_none()
            && self.marks.is_empty()
            && self.extra.is_empty()
            && self.format.is_none()
            && !matches!(self.body, RunBody::Field(_))
    }

    /// The text a field run shows with `values`; `None` for text and chords.
    #[must_use]
    pub fn field_text<'a>(&self, values: &'a FieldValues) -> Option<&'a str> {
        match &self.body {
            RunBody::Field(field) => Some(values.text(field, self.format.as_deref())),
            RunBody::Text(_) | RunBody::Chord(_) => None,
        }
    }
}

named_enum! {
    /// What part of a Bible passage a run is, so the theme can show it
    /// its own way: written as the run's `role`.
    pub enum RunRole {
        /// The words of Jesus.
        WordsOfJesus = "wj",
        /// A section heading (a line of its own before its verse).
        Heading = "heading",
        /// A footnote's caller: its letter, raised. Its footnote's words
        /// are kept in the run's `note`.
        Note = "note",
        /// A footnote's words, on a line of their own after the slide's
        /// text, after their caller.
        Footnote = "footnote",
    }
}

/// The field a run's [`RunRole`] is written in.
pub const ROLE_KEY: &str = "role";

/// The field a footnote caller keeps its footnote's words in.
pub const NOTE_KEY: &str = "note";

impl Run {
    /// What part of a passage the run is, if it says.
    #[must_use]
    pub fn role(&self) -> Option<RunRole> {
        self.extra
            .get(ROLE_KEY)
            .and_then(serde_json::Value::as_str)
            .map(RunRole::from)
    }

    /// The run with `role`.
    #[must_use]
    pub fn with_role(mut self, role: &RunRole) -> Self {
        self.extra.insert(ROLE_KEY.into(), role.as_str().into());
        self
    }

    /// A footnote caller's footnote words.
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        self.extra.get(NOTE_KEY).and_then(serde_json::Value::as_str)
    }
}

/// Whether `line` holds a footnote: a caller and its words, after a
/// passage slide's text.
#[must_use]
pub fn is_footnote_line(line: &Line) -> bool {
    matches!(line, Line::Runs(runs) if runs.iter().any(|r| r.role() == Some(RunRole::Footnote)))
}

/// Whether `line` is a section heading.
#[must_use]
pub fn is_heading_line(line: &Line) -> bool {
    matches!(line, Line::Runs(runs) if !runs.is_empty() && runs.iter().all(|r| r.role() == Some(RunRole::Heading)))
}

/// The field `date`.
pub const DATE_FIELD: &str = "date";

/// How a `date` field can be written, the first being the default.
pub const DATE_FORMATS: [&str; 6] = [
    "weekday_day_month",
    "day_month_year",
    "weekday_day_month_year",
    "short",
    "weekday",
    "time",
];

/// What fields show on a slide: for `date`, the service's date and time in
/// each of [`DATE_FORMATS`], in the interface's language. Filled in by the
/// core from the service shown (or the next service day); empty, a field
/// shows nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct FieldValues {
    /// The date's text in each format, by format name.
    pub date: std::collections::BTreeMap<String, String>,
}

impl FieldValues {
    /// Whether there is nothing to show.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.date.is_empty()
    }

    /// The text `field` shows in `format`: a format Opal doesn't know
    /// shows as the default, and a field it doesn't know shows nothing.
    #[must_use]
    pub fn text(&self, field: &str, format: Option<&str>) -> &str {
        if field != DATE_FIELD {
            return "";
        }
        let format = format
            .filter(|f| DATE_FORMATS.contains(f))
            .unwrap_or(DATE_FORMATS[0]);
        self.date.get(format).map_or("", String::as_str)
    }
}

/// Formatting marks, defined by the format so every copy of Opal reads them
/// the same way. `None` means "not set here", so the value comes from the
/// level below; `Some(false)` turns a mark off.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Marks {
    /// Bold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b: Option<bool>,
    /// Italic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub i: Option<bool>,
    /// Underline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u: Option<bool>,
    /// Strikethrough.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub s: Option<bool>,
    /// Superscript.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sup: Option<bool>,
    /// Subscript.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<bool>,
    /// All capitals or small capitals, drawn so; the words are not changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caps: Option<Caps>,
    /// Weight, 1 to 1000 (400 regular, 700 bold), one of the font's own
    /// weights. A run marked bold is still drawn at least at 700.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// Extra space between letters, in ems (negative draws them closer).
    #[serde(
        default,
        rename = "letterSpacing",
        skip_serializing_if = "Option::is_none"
    )]
    pub letter_spacing: Option<f64>,
    /// Distance between baselines of the lines the run is on, as a multiple
    /// of the font size.
    #[serde(
        default,
        rename = "lineHeight",
        skip_serializing_if = "Option::is_none"
    )]
    pub line_height: Option<f64>,
    /// Text colour, `#RRGGBB` or `#RRGGBBAA`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Highlight colour behind the text, `#RRGGBB` or `#RRGGBBAA`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    /// Size relative to the placeholder's: `1.0` is the same size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// A font family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
}

/// One property of [`Marks`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(missing_docs)] // Each is the mark of the same name.
pub enum MarkProperty {
    Bold,
    Italic,
    Underline,
    Strikethrough,
    Superscript,
    Subscript,
    Caps,
    Weight,
    LetterSpacing,
    LineHeight,
    Color,
    Highlight,
    Size,
    Font,
}

impl MarkProperty {
    /// Every property, in the order the format lists them.
    pub const ALL: [Self; 14] = [
        Self::Bold,
        Self::Italic,
        Self::Underline,
        Self::Strikethrough,
        Self::Superscript,
        Self::Subscript,
        Self::Caps,
        Self::Weight,
        Self::LetterSpacing,
        Self::LineHeight,
        Self::Color,
        Self::Highlight,
        Self::Size,
        Self::Font,
    ];

    /// The property's key in files (`b`, `color`, …).
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Bold => "b",
            Self::Italic => "i",
            Self::Underline => "u",
            Self::Strikethrough => "s",
            Self::Superscript => "sup",
            Self::Subscript => "sub",
            Self::Caps => "caps",
            Self::Weight => "weight",
            Self::LetterSpacing => "letterSpacing",
            Self::LineHeight => "lineHeight",
            Self::Color => "color",
            Self::Highlight => "highlight",
            Self::Size => "size",
            Self::Font => "font",
        }
    }
}

impl Marks {
    /// Whether no mark is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        MarkProperty::ALL.iter().all(|&p| !self.is_set(p))
    }

    /// Whether `property` is set.
    #[must_use]
    pub const fn is_set(&self, property: MarkProperty) -> bool {
        match property {
            MarkProperty::Bold => self.b.is_some(),
            MarkProperty::Italic => self.i.is_some(),
            MarkProperty::Underline => self.u.is_some(),
            MarkProperty::Strikethrough => self.s.is_some(),
            MarkProperty::Superscript => self.sup.is_some(),
            MarkProperty::Subscript => self.sub.is_some(),
            MarkProperty::Caps => self.caps.is_some(),
            MarkProperty::Weight => self.weight.is_some(),
            MarkProperty::LetterSpacing => self.letter_spacing.is_some(),
            MarkProperty::LineHeight => self.line_height.is_some(),
            MarkProperty::Color => self.color.is_some(),
            MarkProperty::Highlight => self.highlight.is_some(),
            MarkProperty::Size => self.size.is_some(),
            MarkProperty::Font => self.font.is_some(),
        }
    }

    /// Copies `property` from `other` into `self`.
    pub fn copy_from(&mut self, other: &Self, property: MarkProperty) {
        match property {
            MarkProperty::Bold => self.b = other.b,
            MarkProperty::Italic => self.i = other.i,
            MarkProperty::Underline => self.u = other.u,
            MarkProperty::Strikethrough => self.s = other.s,
            MarkProperty::Superscript => self.sup = other.sup,
            MarkProperty::Subscript => self.sub = other.sub,
            MarkProperty::Caps => self.caps.clone_from(&other.caps),
            MarkProperty::Weight => self.weight = other.weight,
            MarkProperty::LetterSpacing => self.letter_spacing = other.letter_spacing,
            MarkProperty::LineHeight => self.line_height = other.line_height,
            MarkProperty::Color => self.color.clone_from(&other.color),
            MarkProperty::Highlight => self.highlight.clone_from(&other.highlight),
            MarkProperty::Size => self.size = other.size,
            MarkProperty::Font => self.font.clone_from(&other.font),
        }
    }
}

named_enum! {
    /// How letters are capitalised when drawn. Drawing only: the words in
    /// the file, the search index and the editor are unchanged.
    pub enum Caps {
        /// As written (turns off caps set by a level below).
        None = "none",
        /// ALL CAPITALS.
        All = "all",
        /// Small capitals: lower-case letters drawn as small capitals, from
        /// the font's own small capitals where it has them.
        Small = "small",
    }
}

named_enum! {
    /// Where letters sit against the line: on it, raised small or lowered
    /// small.
    pub enum TextPosition {
        /// On the baseline (turns off a position set by a level below).
        Normal = "normal",
        /// Superscript: smaller and raised.
        Super = "super",
        /// Subscript: smaller and lowered.
        Sub = "sub",
    }
}

/// Whether `text` is `#RRGGBB` or `#RRGGBBAA`.
#[must_use]
pub fn is_colour(text: &str) -> bool {
    text.strip_prefix('#')
        .is_some_and(|hex| matches!(hex.len(), 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A piece of a plain-text line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment<'a> {
    /// Lyrics, with escapes removed.
    Text(Cow<'a, str>),
    /// The text inside `[` `]`.
    Chord(&'a str),
}

/// Splits a plain-text line into lyrics and inline chords.
///
/// `[G]` is a chord. `\[` is a literal `[`, `\\` a literal `\`, and any
/// other `\` is itself. A `[` with no closing `]`, or `[]`, is literal text.
#[must_use]
pub fn parse_inline(line: &str) -> Vec<Segment<'_>> {
    let bytes = line.as_bytes();
    let mut segments = Vec::new();
    // Pending text starts at `start`; once it has an escape it is copied
    // into `owned`, otherwise it borrows from `line`.
    let mut start = 0;
    let mut owned: Option<String> = None;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if matches!(bytes.get(i + 1), Some(b'[' | b'\\')) => {
                let buffer = owned.get_or_insert_with(String::new);
                buffer.push_str(&line[start..i]);
                buffer.push(char::from(bytes[i + 1]));
                i += 2;
                start = i;
            }
            b'[' => {
                if let Some(close) = chord_end(line, i) {
                    push_text(&mut segments, line, start, i, owned.take());
                    segments.push(Segment::Chord(&line[i + 1..close]));
                    i = close + 1;
                    start = i;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    push_text(&mut segments, line, start, bytes.len(), owned.take());
    segments
}

/// The position of the `]` closing a chord opened at `open`: the next `[`
/// or `]`, if it is a `]` and the chord is not empty.
fn chord_end(line: &str, open: usize) -> Option<usize> {
    let offset = line[open + 1..].find(['[', ']'])?;
    let close = open + 1 + offset;
    (offset > 0 && line.as_bytes()[close] == b']').then_some(close)
}

fn push_text<'a>(
    segments: &mut Vec<Segment<'a>>,
    line: &'a str,
    start: usize,
    end: usize,
    owned: Option<String>,
) {
    let text = match owned {
        Some(mut buffer) => {
            buffer.push_str(&line[start..end]);
            Cow::Owned(buffer)
        }
        None => Cow::Borrowed(&line[start..end]),
    };
    if !text.is_empty() {
        segments.push(Segment::Text(text));
    }
}

/// Writes segments as a plain-text line, escaping `[` and `\` in lyrics.
#[must_use]
pub fn format_inline(segments: &[Segment<'_>]) -> String {
    let mut out = String::new();
    for segment in segments {
        match segment {
            Segment::Text(text) => {
                for c in text.chars() {
                    if matches!(c, '[' | '\\') {
                        out.push('\\');
                    }
                    out.push(c);
                }
            }
            Segment::Chord(chord) => {
                out.push('[');
                out.push_str(chord);
                out.push(']');
            }
        }
    }
    out
}

impl Line {
    /// An optional break.
    #[must_use]
    pub fn optional_break() -> Self {
        Self::Break(SlideBreak {
            kind: BreakKind::Optional,
            extra: Extra::new(),
        })
    }

    /// Whether this is a break rather than a line of text.
    #[must_use]
    pub const fn is_break(&self) -> bool {
        matches!(self, Self::Break(_))
    }

    /// Whether this is an optional break. Breaks of kinds this version does
    /// not know are kept in files and ignored when showing slides.
    #[must_use]
    pub fn is_optional_break(&self) -> bool {
        matches!(self, Self::Break(b) if b.kind == BreakKind::Optional)
    }

    /// The lyrics without chords or formatting, for search and previews.
    /// Empty for a break.
    #[must_use]
    pub fn plain_text(&self) -> String {
        match self {
            Self::Break(_) => String::new(),
            Self::Text(text) => parse_inline(text)
                .into_iter()
                .filter_map(|segment| match segment {
                    Segment::Text(text) => Some(text),
                    Segment::Chord(_) => None,
                })
                .collect(),
            Self::Runs(runs) => runs
                .iter()
                .filter_map(|run| match &run.body {
                    RunBody::Text(text) => Some(text.as_str()),
                    RunBody::Chord(_) | RunBody::Field(_) => None,
                })
                .collect(),
        }
    }

    /// The line's text as it shows with `values`: [`Line::plain_text`]
    /// with each field's text in its place.
    #[must_use]
    pub fn shown_text(&self, values: &FieldValues) -> String {
        match self {
            Self::Runs(runs) if runs.iter().any(|r| matches!(r.body, RunBody::Field(_))) => runs
                .iter()
                .filter_map(|run| match &run.body {
                    RunBody::Text(text) => Some(text.as_str()),
                    RunBody::Field(_) => run.field_text(values),
                    RunBody::Chord(_) => None,
                })
                .collect(),
            _ => self.plain_text(),
        }
    }

    /// Where [`Line::shown_text`] has raised or lowered text (verse
    /// numbers, footnote letters, chemical formulas): each part's first
    /// character and the one after its last, counted in characters.
    #[must_use]
    pub fn raised_parts(&self, values: &FieldValues) -> Vec<(usize, usize)> {
        let Self::Runs(runs) = self else {
            return Vec::new();
        };
        let mut parts: Vec<(usize, usize)> = Vec::new();
        let mut at = 0;
        for run in runs {
            let text = match &run.body {
                RunBody::Text(text) => text.as_str(),
                RunBody::Field(_) => run.field_text(values).unwrap_or_default(),
                RunBody::Chord(_) => continue,
            };
            let end = at + text.chars().count();
            if end > at && (run.marks.sup == Some(true) || run.marks.sub == Some(true)) {
                match parts.last_mut() {
                    Some(last) if last.1 == at => last.1 = end,
                    _ => parts.push((at, end)),
                }
            }
            at = end;
        }
        parts
    }

    /// The line's text for search: [`Line::plain_text`] with each field's
    /// name (`date`) in its place, as its value depends on the service.
    #[must_use]
    pub fn search_text(&self) -> String {
        match self {
            Self::Runs(runs) if self.has_fields() => runs
                .iter()
                .filter_map(|run| match &run.body {
                    RunBody::Text(text) | RunBody::Field(text) => Some(text.as_str()),
                    RunBody::Chord(_) => None,
                })
                .collect(),
            _ => self.plain_text(),
        }
    }

    /// Whether the line has a field.
    #[must_use]
    pub fn has_fields(&self) -> bool {
        matches!(self, Self::Runs(runs) if runs.iter().any(|r| matches!(r.body, RunBody::Field(_))))
    }

    /// The chords in the line, in order.
    #[must_use]
    pub fn chords(&self) -> Vec<&str> {
        match self {
            Self::Break(_) => Vec::new(),
            Self::Text(text) => parse_inline(text)
                .into_iter()
                .filter_map(|segment| match segment {
                    Segment::Chord(chord) => Some(chord),
                    Segment::Text(_) => None,
                })
                .collect(),
            Self::Runs(runs) => runs
                .iter()
                .filter_map(|run| match &run.body {
                    RunBody::Chord(chord) => Some(chord.as_str()),
                    RunBody::Text(_) | RunBody::Field(_) => None,
                })
                .collect(),
        }
    }

    /// The styles the line's runs use.
    pub fn styles(&self) -> impl Iterator<Item = &StyleId> {
        let runs = match self {
            Self::Text(_) | Self::Break(_) => &[][..],
            Self::Runs(runs) => runs.as_slice(),
        };
        runs.iter().filter_map(|run| run.style.as_ref())
    }

    /// The line as runs: a plain line becomes unformatted text and chord
    /// runs.
    #[must_use]
    /// A break has no runs.
    pub fn to_runs(&self) -> Vec<Run> {
        match self {
            Self::Break(_) => Vec::new(),
            Self::Runs(runs) => runs.clone(),
            Self::Text(text) => parse_inline(text)
                .into_iter()
                .map(|segment| match segment {
                    Segment::Text(text) => Run::text(text),
                    Segment::Chord(chord) => Run::chord(chord),
                })
                .collect(),
        }
    }

    /// The simplest line for `runs`: a plain string when no run has
    /// formatting, otherwise the runs themselves. Editors call this before
    /// saving so unformatted lines stay readable in the file.
    #[must_use]
    pub fn from_runs(runs: Vec<Run>) -> Self {
        if !runs.iter().all(Run::is_plain) {
            return Self::Runs(runs);
        }
        let segments: Vec<Segment<'_>> = runs
            .iter()
            .map(|run| match &run.body {
                RunBody::Text(text) => Segment::Text(Cow::Borrowed(text)),
                RunBody::Chord(chord) => Segment::Chord(chord),
                // Never reached: a field is never plain.
                RunBody::Field(_) => Segment::Text(Cow::Borrowed("")),
            })
            .collect();
        Self::Text(format_inline(&segments))
    }

    /// The line with its chords transposed. Everything else, including how
    /// a plain line was escaped, is kept byte for byte.
    #[must_use]
    pub fn transposed(&self, transposition: &Transposition) -> Self {
        match self {
            Self::Break(_) => self.clone(),
            Self::Runs(runs) => Self::Runs(
                runs.iter()
                    .map(|run| match &run.body {
                        RunBody::Chord(chord) => Run {
                            body: RunBody::Chord(transposition.chord_text(chord)),
                            ..run.clone()
                        },
                        RunBody::Text(_) | RunBody::Field(_) => run.clone(),
                    })
                    .collect(),
            ),
            Self::Text(text) => {
                let mut out = String::with_capacity(text.len());
                let mut rest = text.as_str();
                // Walk the line with the same rules as `parse_inline`,
                // copying everything except chord text.
                loop {
                    let Some(at) = next_chord(rest) else {
                        out.push_str(rest);
                        break;
                    };
                    let (open, close) = at;
                    out.push_str(&rest[..=open]);
                    out.push_str(&transposition.chord_text(&rest[open + 1..close]));
                    out.push(']');
                    rest = &rest[close + 1..];
                }
                Self::Text(out)
            }
        }
    }
}

/// The byte positions of the next chord's `[` and `]`.
fn next_chord(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if matches!(bytes.get(i + 1), Some(b'[' | b'\\')) => i += 2,
            b'[' => match chord_end(text, i) {
                Some(close) => return Some((i, close)),
                None => i += 1,
            },
            _ => i += 1,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::Key;

    fn chord(text: &str) -> Segment<'_> {
        Segment::Chord(text)
    }

    fn text(text: &str) -> Segment<'_> {
        Segment::Text(Cow::Borrowed(text))
    }

    #[test]
    fn inline_chords() {
        assert_eq!(
            parse_inline("Amazing [G]grace, how [C]sweet"),
            [
                text("Amazing "),
                chord("G"),
                text("grace, how "),
                chord("C"),
                text("sweet")
            ]
        );
        assert_eq!(parse_inline("[D]"), [chord("D")]);
        assert_eq!(parse_inline(r"a \[b] c"), [text("a [b] c")]);
        assert_eq!(
            parse_inline(r"a\\[G]b"),
            [text(r"a\"), chord("G"), text("b")]
        );
        assert_eq!(parse_inline(r"C:\path"), [text(r"C:\path")]);
        assert_eq!(parse_inline("open [ only"), [text("open [ only")]);
        assert_eq!(parse_inline("empty [] here"), [text("empty [] here")]);
        assert_eq!(parse_inline("[a[G]b"), [text("[a"), chord("G"), text("b")]);
        assert_eq!(parse_inline(""), []);
    }

    #[test]
    fn inline_round_trip() {
        let segments = [text(r"a [b] \ c"), chord("G"), text("d")];
        let line = format_inline(&segments);
        assert_eq!(line, r"a \[b] \\ c[G]d");
        assert_eq!(parse_inline(&line), segments);
    }

    #[test]
    fn plain_text_and_chords() {
        let line = Line::Text(r"Amazing [G]grace \[x]".into());
        assert_eq!(line.plain_text(), "Amazing grace [x]");
        assert_eq!(line.chords(), ["G"]);
        let runs = Line::Runs(vec![Run::text("Was "), Run::chord("D"), Run::text("blind")]);
        assert_eq!(runs.plain_text(), "Was blind");
        assert_eq!(runs.chords(), ["D"]);
    }

    #[test]
    fn plain_runs_become_text() {
        let line = Line::Text(r"Amazing [G]grace \[x]".into());
        assert_eq!(Line::from_runs(line.to_runs()), line);
        let mut bold = Run::text("bold");
        bold.marks.b = Some(true);
        assert!(matches!(Line::from_runs(vec![bold]), Line::Runs(_)));
    }

    #[test]
    fn transposing_keeps_the_rest_of_the_line() {
        let t = crate::music::Transposition::between(
            Key::parse("G").unwrap(),
            Key::parse("A").unwrap(),
        );
        let line = Line::Text(r"\[sic] Amazing [G]grace [N.C.] how [D/F#]sweet [".into());
        assert_eq!(
            line.transposed(&t),
            Line::Text(r"\[sic] Amazing [A]grace [N.C.] how [E/G#]sweet [".into())
        );
        let runs = Line::Runs(vec![Run::text("a"), Run::chord("C")]);
        assert_eq!(
            runs.transposed(&t),
            Line::Runs(vec![Run::text("a"), Run::chord("D")])
        );
    }

    #[test]
    fn colours() {
        assert!(is_colour("#F5C542"));
        assert!(is_colour("#f5c54280"));
        assert!(!is_colour("F5C542"));
        assert!(!is_colour("#F5C54"));
        assert!(!is_colour("#GGGGGG"));
    }
}
