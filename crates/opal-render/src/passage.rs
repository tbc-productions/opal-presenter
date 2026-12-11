//! A Bible passage's parts drawn as the theme says (`content.bible`):
//! Jesus' words, section headings and footnotes.
//!
//! Slides arrive with their parts marked ([`TextRole`]). Here each part
//! gets the theme's look over the body text's, or is left out when the
//! theme hides it. The footnotes go to the theme's `footnotes` area when it
//! has one; without one they stay after the body text, smaller, below a
//! short rule when the theme has it on.
//!
//! Songs' section labels are here too (`content.song`): the label line
//! that starts each of a section's slides.

use opal_model::theme::{BibleLook, PartLook, Size, SongLook};

use crate::slide::{Rgba, Script, Span, SpanStyle, TextBlock, TextLine, TextRole};

/// Footnotes in the body area, as a fraction of the body text's size.
pub const FOOTNOTE_SIZE: f32 = 0.6;

/// The rule above footnotes in the body area: em dashes at the footnote
/// size, about 6 % of a wide slide's width.
const RULE: &str = "\u{2014}\u{2014}\u{2014}";

/// The rule's opacity.
const RULE_ALPHA: f32 = 0.6;

/// `look`'s marks over `style`: colour, weight, italic, font and caps.
fn apply(style: &mut SpanStyle, look: Option<&PartLook>) {
    let Some(look) = look else {
        return;
    };
    let marks = SpanStyle::from_marks(&look.marks());
    if marks.colour.is_some() {
        style.colour = marks.colour;
    }
    if marks.weight.is_some() {
        style.weight = marks.weight;
        style.bold = None;
    }
    if marks.italic.is_some() {
        style.italic = marks.italic;
    }
    if marks.font.is_some() {
        style.font = marks.font;
    }
    if marks.caps != crate::Caps::Normal {
        style.caps = marks.caps;
    }
}

/// A passage slide's text drawn as `look` says, and its footnotes apart:
/// the body (with the footnotes after it when `footnotes_apart` is off)
/// and the footnotes for a `footnotes` area (when it is on). `body_size`
/// is the body text's size in pixels on `canvas`, for headings' own size,
/// and `body_colour` its colour, for the rule when footnotes have none.
#[must_use]
pub fn style_passage(
    block: &TextBlock,
    look: &BibleLook,
    (body_size, body_colour): (f64, Rgba),
    canvas: Size,
    footnotes_apart: bool,
) -> (TextBlock, Option<TextBlock>) {
    let mut body = TextBlock {
        lines: Vec::new(),
        language: block.language.clone(),
    };
    let mut notes = TextBlock {
        lines: Vec::new(),
        language: block.language.clone(),
    };
    let heading_size = look
        .headings
        .as_ref()
        .and_then(|h| h.size.as_ref())
        .map(|size| size.resolve(canvas.height, canvas))
        .filter(|size| size.is_finite() && *size > 0.0 && body_size > 0.0)
        .map(|size| (size / body_size) as f32);
    let verse_colour = look
        .footnotes
        .as_ref()
        .and_then(|l| l.color.as_deref())
        .and_then(Rgba::parse_hex);
    for line in &block.lines {
        if line.is_footnote() {
            if look.shows_footnotes() {
                let mut line = line.clone();
                for span in &mut line.spans {
                    apply(&mut span.style, look.footnotes.as_ref());
                    if !footnotes_apart {
                        span.style.size *= FOOTNOTE_SIZE;
                    }
                }
                notes.lines.push(line);
            }
            continue;
        }
        if line.is_heading() {
            if look.shows_headings() {
                let mut line = line.clone();
                for span in &mut line.spans {
                    apply(&mut span.style, look.headings.as_ref());
                    if let Some(size) = heading_size {
                        span.style.size = size;
                    }
                }
                body.lines.push(line);
            }
            continue;
        }
        let mut line = line.clone();
        line.spans
            .retain(|span| span.style.role != Some(TextRole::Note) || look.shows_footnotes());
        for span in &mut line.spans {
            match span.style.role {
                Some(TextRole::WordsOfJesus) if look.shows_words_of_jesus() => {
                    apply(&mut span.style, look.words_of_jesus.as_ref());
                }
                Some(TextRole::Note) => {
                    apply(&mut span.style, look.footnotes.as_ref());
                    span.style.script = Script::Super;
                }
                // Verse numbers take the footnotes' quieter colour.
                None if span.style.script == Script::Super && span.style.colour.is_none() => {
                    span.style.colour = verse_colour;
                }
                _ => {}
            }
        }
        merge_spans(&mut line);
        body.lines.push(line);
    }
    if notes.lines.is_empty() {
        return (body, None);
    }
    let rule = look.footnote_rule().then(|| {
        let colour = look
            .footnotes
            .as_ref()
            .and_then(|l| l.color.as_deref())
            .and_then(Rgba::parse_hex)
            .unwrap_or(body_colour);
        TextLine {
            spans: vec![Span {
                text: RULE.to_owned(),
                style: SpanStyle {
                    size: if footnotes_apart { 1.0 } else { FOOTNOTE_SIZE },
                    colour: Some(colour.with_alpha(RULE_ALPHA)),
                    role: Some(TextRole::Footnote),
                    ..SpanStyle::default()
                },
            }],
            chords: Vec::new(),
        }
    });
    if footnotes_apart {
        notes.lines.splice(0..0, rule);
        return (body, Some(notes));
    }
    body.lines.extend(rule);
    body.lines.append(&mut notes.lines);
    (body, None)
}

/// A song section's label as the first line of its slide, in the theme's
/// label look (see [`style_passage`] for `body_size` and `canvas`): the
/// label, then a space and Continued on the section's later slides.
#[must_use]
pub fn label_line(
    label: &str,
    later: bool,
    look: &SongLook,
    body_size: f64,
    canvas: Size,
) -> TextLine {
    let continued = look.continued().trim();
    let text = if later && !continued.is_empty() {
        format!("{} {continued}", label.trim())
    } else {
        label.trim().to_owned()
    };
    let part = look.section_label.as_ref();
    let mut style = SpanStyle {
        role: Some(TextRole::Label),
        ..SpanStyle::default()
    };
    apply(&mut style, part);
    if let Some(size) = part
        .and_then(|l| l.size.as_ref())
        .map(|size| size.resolve(canvas.height, canvas))
        .filter(|size| size.is_finite() && *size > 0.0 && body_size > 0.0)
    {
        style.size = (size / body_size) as f32;
    }
    TextLine {
        spans: vec![Span { text, style }],
        chords: Vec::new(),
    }
}

/// The section label of a piece of a slide split to fit, after its first:
/// the first piece's label line, marked as carrying on.
#[must_use]
pub fn continued_label(first: &TextLine, look: &SongLook) -> Option<TextLine> {
    if !first.is_label() {
        return None;
    }
    let mut line = first.clone();
    let continued = look.continued().trim();
    if let Some(span) = line.spans.first_mut()
        && !continued.is_empty()
        && !span.text.ends_with(continued)
    {
        span.text = format!("{} {continued}", span.text);
    }
    Some(line)
}

/// Joins neighbouring spans that look the same.
fn merge_spans(line: &mut TextLine) {
    let mut merged: Vec<Span> = Vec::with_capacity(line.spans.len());
    for span in line.spans.drain(..) {
        match merged.last_mut() {
            Some(last) if last.style == span.style => last.text.push_str(&span.text),
            _ => merged.push(span),
        }
    }
    line.spans = merged;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str, role: Option<TextRole>) -> Span {
        Span {
            text: text.into(),
            style: SpanStyle {
                role,
                script: if role == Some(TextRole::Note) {
                    Script::Super
                } else {
                    Script::Normal
                },
                ..SpanStyle::default()
            },
        }
    }

    fn block() -> TextBlock {
        let line = |spans: Vec<Span>| TextLine {
            spans,
            chords: Vec::new(),
        };
        TextBlock {
            lines: vec![
                line(vec![span("The Answer", Some(TextRole::Heading))]),
                line(vec![
                    span("He said, ", None),
                    span("Love.", Some(TextRole::WordsOfJesus)),
                    span("a", Some(TextRole::Note)),
                ]),
                line(vec![
                    span("a", Some(TextRole::Note)),
                    span(" ", None),
                    span("Or above", Some(TextRole::Footnote)),
                ]),
            ],
            language: None,
        }
    }

    fn texts(block: &TextBlock) -> Vec<String> {
        block.lines.iter().map(TextLine::text).collect()
    }

    const CANVAS: Size = Size {
        width: 1920.0,
        height: 1080.0,
    };

    #[test]
    fn without_a_footnotes_area_they_follow_the_words_below_a_rule() {
        let look = BibleLook {
            words_of_jesus: Some(PartLook {
                color: Some("#FF0000".into()),
                ..PartLook::default()
            }),
            ..BibleLook::default()
        };
        let (body, apart) = style_passage(&block(), &look, (60.0, Rgba::WHITE), CANVAS, false);
        assert_eq!(apart, None);
        assert_eq!(
            texts(&body),
            ["The Answer", "He said, Love.a", RULE, "a Or above"]
        );
        let jesus = &body.lines[1].spans[1];
        assert_eq!(jesus.style.colour, Rgba::parse_hex("#FF0000"));
        assert!((body.lines[3].spans[2].style.size - FOOTNOTE_SIZE).abs() < 1e-6);
    }

    #[test]
    fn with_a_footnotes_area_they_go_there_under_the_rule() {
        let look = BibleLook::default();
        let (body, apart) = style_passage(&block(), &look, (60.0, Rgba::WHITE), CANVAS, true);
        assert_eq!(texts(&body), ["The Answer", "He said, Love.a"]);
        assert_eq!(texts(&apart.unwrap()), [RULE, "a Or above"]);
    }

    #[test]
    fn hidden_parts_are_left_out() {
        let hidden = || {
            Some(PartLook {
                show: Some(false),
                ..PartLook::default()
            })
        };
        let look = BibleLook {
            headings: hidden(),
            footnotes: hidden(),
            ..BibleLook::default()
        };
        let (body, apart) = style_passage(&block(), &look, (60.0, Rgba::WHITE), CANVAS, false);
        assert_eq!(texts(&body), ["He said, Love."]);
        assert_eq!(apart, None);
        let (body, _) = style_passage(&block(), &look, (60.0, Rgba::WHITE), CANVAS, true);
        assert_eq!(texts(&body), ["He said, Love."]);
    }

    #[test]
    fn without_the_rule_and_with_a_heading_size() {
        let look = BibleLook {
            headings: Some(PartLook {
                size: Some(opal_model::theme::Length::Fraction(0.04)),
                ..PartLook::default()
            }),
            footnotes: Some(PartLook {
                rule: Some(false),
                ..PartLook::default()
            }),
            ..BibleLook::default()
        };
        let (body, _) = style_passage(&block(), &look, (86.4, Rgba::WHITE), CANVAS, false);
        assert_eq!(
            texts(&body),
            ["The Answer", "He said, Love.a", "a Or above"]
        );
        assert!((body.lines[0].spans[0].style.size - 0.5).abs() < 1e-6);
    }
}
