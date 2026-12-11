//! Library content to slides: resolved lines and reusable styles become
//! [`Slide`]s.
//!
//! Formatting is worked out per run with [`opal_model::style::resolve_marks`]:
//! the run's own marks, then the theme's override for its style, then the
//! library's style (or the item's fallback snapshot), then the placeholder.
//! Theme overrides arrive as a map, which is empty until M3 themes exist.
//!
//! A mark that cannot be honoured (a colour that does not parse, a font that
//! is not installed) is dropped and the placeholder's value used, so text
//! always renders.

use std::collections::BTreeMap;

use opal_model::style::{StyleLookup, StyleSources, resolve_marks};
use opal_model::text::{FieldValues, Line, Marks, RunBody, RunRole};
use opal_model::{ResolvedSlide, ResolvedText, StyleFallback, StyleId};

use crate::slide::{
    Chord, ChordDisplay, Rgba, Script, Slide, SlideStyle, Span, SpanStyle, TextBlock, TextLine,
    TextRole,
};

/// The smallest and largest relative size a run may have. Values outside
/// (or not finite) are clamped, so a typo cannot make text vanish or fill
/// the screen with one letter.
const SIZE_RANGE: (f32, f32) = (0.1, 10.0);

/// Where formatting comes from when building slides from an item.
///
/// Owns its maps so it can be kept with the slides it describes; borrow it
/// as [`StyleSources`] with [`ItemStyles::sources`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemStyles {
    /// The current theme's overrides by style. Empty until M3.
    pub theme_overrides: BTreeMap<StyleId, Marks>,
    /// The item's fallback snapshots (its `styleFallbacks`).
    pub fallbacks: BTreeMap<StyleId, StyleFallback>,
}

impl ItemStyles {
    /// The item's own fallbacks and no theme overrides.
    #[must_use]
    pub fn for_item(item: &opal_model::Item) -> Self {
        Self {
            theme_overrides: BTreeMap::new(),
            fallbacks: item.style_fallbacks.clone(),
        }
    }

    /// These sources with `library` as the library's styles.
    #[must_use]
    pub fn sources<'a>(&'a self, library: &'a dyn StyleLookup) -> StyleSources<'a> {
        StyleSources {
            theme_overrides: &self.theme_overrides,
            library,
            fallbacks: &self.fallbacks,
            palette: None,
        }
    }
}

/// How slides built from content look, apart from their text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SlideLook {
    /// The placeholder's formatting.
    pub style: SlideStyle,
    /// Whether chords are drawn.
    pub chords: ChordDisplay,
    /// The names chords are drawn with (`H` for B in German, `Sol` for G
    /// in neo-Latin).
    pub notation: opal_model::Notation,
    /// What fields show (the service's date); with none, a field shows
    /// nothing.
    pub fields: FieldValues,
}

impl Slide {
    /// The slide for a resolved slide of a song or slides item. A second
    /// language, if the slide has one, becomes the secondary block.
    #[must_use]
    pub fn from_resolved(
        slide: &ResolvedSlide,
        sources: &StyleSources<'_>,
        look: &SlideLook,
    ) -> Self {
        let mut built = Self {
            primary: TextBlock::from_resolved(&slide.primary, sources, &look.fields),
            secondary: slide
                .secondary
                .as_ref()
                .map(|text| TextBlock::from_resolved(text, sources, &look.fields))
                .filter(|block| !block.is_empty()),
            style: look.style.clone(),
            chords: look.chords,
            optional_breaks: slide.primary.breaks.clone(),
            ..Self::default()
        };
        if look.chords != ChordDisplay::Hidden {
            let blocks = std::iter::once(&mut built.primary).chain(built.secondary.as_mut());
            for chord in blocks
                .flat_map(|b| &mut b.lines)
                .flat_map(|l| &mut l.chords)
            {
                chord.name = look.notation.show(&chord.name);
            }
        }
        built
    }
}

impl TextBlock {
    /// A block from one language of a resolved slide, keeping its language
    /// tag for casing.
    #[must_use]
    pub fn from_resolved(
        text: &ResolvedText,
        sources: &StyleSources<'_>,
        fields: &FieldValues,
    ) -> Self {
        Self {
            language: text.language.as_ref().map(|tag| tag.as_str().to_owned()),
            ..Self::from_lines(&text.lines, sources, fields)
        }
    }

    /// A block from an item's lines, with `fields` filled in.
    #[must_use]
    pub fn from_lines(lines: &[Line], sources: &StyleSources<'_>, fields: &FieldValues) -> Self {
        Self {
            lines: lines
                .iter()
                .map(|line| TextLine::from_line(line, sources, fields))
                .collect(),
            language: None,
        }
    }
}

impl TextLine {
    /// A line from an item's line: text runs become spans with their
    /// effective formatting, chord runs become chords at the position
    /// they precede, and field runs show their text from `fields` with
    /// their formatting.
    #[must_use]
    pub fn from_line(line: &Line, sources: &StyleSources<'_>, fields: &FieldValues) -> Self {
        let mut out = Self::default();
        let mut length = 0;
        for run in line.to_runs() {
            match &run.body {
                RunBody::Chord(name) => {
                    let name = name.trim();
                    if !name.is_empty() {
                        out.chords.push(Chord {
                            at: length,
                            name: name.to_owned(),
                        });
                    }
                }
                RunBody::Text(_) | RunBody::Field(_) => {
                    let text = match &run.body {
                        RunBody::Text(text) => text.as_str(),
                        _ => run.field_text(fields).unwrap_or_default(),
                    };
                    // A line never breaks inside: stray line breaks in a
                    // run become spaces.
                    let text = text.replace(['\r', '\n'], " ");
                    if text.is_empty() {
                        continue;
                    }
                    length += text.len();
                    let marks = resolve_marks(&run, sources).marks;
                    let named = |colour: &Option<String>| {
                        colour
                            .as_deref()
                            .filter(|c| Rgba::parse_hex(c).is_none())
                            .and_then(|c| sources.palette?.colour(c))
                            .map(|c| Rgba([c.r, c.g, c.b, c.a]))
                    };
                    let (colour, highlight) = (named(&marks.color), named(&marks.highlight));
                    let mut style = SpanStyle {
                        role: run.role().and_then(|role| match role {
                            RunRole::WordsOfJesus => Some(TextRole::WordsOfJesus),
                            RunRole::Heading => Some(TextRole::Heading),
                            RunRole::Note => Some(TextRole::Note),
                            RunRole::Footnote => Some(TextRole::Footnote),
                            RunRole::Unknown(_) => None,
                        }),
                        ..SpanStyle::from_marks(&marks)
                    };
                    // Colours that name the theme's palette.
                    style.colour = style.colour.or(colour);
                    style.highlight = style.highlight.or(highlight);
                    match out.spans.last_mut() {
                        Some(last) if last.style == style => last.text.push_str(&text),
                        _ => out.spans.push(Span { text, style }),
                    }
                }
            }
        }
        out
    }
}

impl SpanStyle {
    /// The drawable form of effective marks. Unset marks, colours that do
    /// not parse and empty font names leave the placeholder's formatting.
    #[must_use]
    pub fn from_marks(marks: &Marks) -> Self {
        let script = match (marks.sup, marks.sub) {
            (Some(true), _) => Script::Super,
            (_, Some(true)) => Script::Sub,
            _ => Script::Normal,
        };
        #[allow(clippy::cast_possible_truncation, reason = "clamped to a small range")]
        let size = marks
            .size
            .map(|size| size as f32)
            .filter(|size| size.is_finite() && *size > 0.0)
            .map_or(1.0, |size| size.clamp(SIZE_RANGE.0, SIZE_RANGE.1));
        Self {
            bold: marks.b,
            italic: marks.i,
            underline: marks.u == Some(true),
            strikethrough: marks.s == Some(true),
            script,
            colour: marks.color.as_deref().and_then(Rgba::parse_hex),
            highlight: marks.highlight.as_deref().and_then(Rgba::parse_hex),
            size,
            font: marks
                .font
                .as_deref()
                .map(str::trim)
                .filter(|font| !font.is_empty())
                .map(str::to_owned),
            caps: match marks.caps {
                Some(opal_model::text::Caps::All) => crate::Caps::All,
                Some(opal_model::text::Caps::Small) => crate::Caps::Small,
                // Unknown values from newer files draw as written.
                Some(opal_model::text::Caps::None | opal_model::text::Caps::Unknown(_)) | None => {
                    crate::Caps::Normal
                }
            },
            // Numbers out of range are ignored, as the validator warns.
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "checked to be 1 to 1000"
            )]
            weight: marks
                .weight
                .filter(|w| w.is_finite() && (1.0..=1000.0).contains(w))
                .map(|w| w.round() as u16),
            #[allow(clippy::cast_possible_truncation, reason = "small spacing")]
            letter_spacing: marks
                .letter_spacing
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(-0.5, 2.0) as f32),
            #[allow(clippy::cast_possible_truncation, reason = "small multiples")]
            line_height: marks
                .line_height
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(|v| v.clamp(0.5, 5.0) as f32),
            role: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use opal_model::style::NoStyles;
    use opal_model::{Item, LanguageChoice, LanguageTag, StyleDefinition, VariationId};

    use super::*;

    const BE_THOU: &[u8] = include_bytes!("../../../schemas/examples/be-thou-my-vision.opal");
    const AMAZING: &[u8] = include_bytes!("../../../schemas/examples/amazing-grace.opal");
    const EMPHASIS: &[u8] = include_bytes!("../../../schemas/examples/emphasis.opal");

    fn item(bytes: &[u8]) -> Item {
        Item::from_slice(bytes).unwrap().item
    }

    #[test]
    fn plain_lines_keep_chord_positions() {
        let styles = ItemStyles::default();
        let line = TextLine::from_line(
            &Line::Text("Amazing [G]grace, how [C]sweet".into()),
            &styles.sources(&NoStyles),
            &FieldValues::default(),
        );
        assert_eq!(line.text(), "Amazing grace, how sweet");
        assert_eq!(line.spans.len(), 1, "unformatted runs merge");
        let at: Vec<_> = line
            .chords
            .iter()
            .map(|c| (c.at, c.name.as_str()))
            .collect();
        assert_eq!(at, [(8, "G"), (19, "C")]);
        assert_eq!(&line.text()[8..], "grace, how sweet");
    }

    #[test]
    fn a_date_field_shows_the_service_date_with_its_marks() {
        let styles = ItemStyles::default();
        let line: Line = serde_json::from_str(
            r#"[{"text": "Notices for "}, {"field": "date", "format": "weekday", "b": true}]"#,
        )
        .unwrap();
        let mut fields = FieldValues::default();
        fields.date.insert("weekday".into(), "Sunday".into());
        let shown = TextLine::from_line(&line, &styles.sources(&NoStyles), &fields);
        assert_eq!(shown.text(), "Notices for Sunday");
        assert_eq!(shown.spans[1].style.bold, Some(true));
        // With no date to show, the field shows nothing.
        let empty = TextLine::from_line(&line, &styles.sources(&NoStyles), &FieldValues::default());
        assert_eq!(empty.text(), "Notices for ");
    }

    #[test]
    fn shown_chords_take_the_notation() {
        let song = item(BE_THOU);
        let styles = ItemStyles::for_item(&song);
        let resolved = song.resolve(None, None).unwrap();
        let names = |look: &SlideLook| -> Vec<String> {
            let slide = Slide::from_resolved(&resolved.slides[0], &styles.sources(&NoStyles), look);
            slide.primary.lines[1]
                .chords
                .iter()
                .map(|c| c.name.clone())
                .collect()
        };
        let german = SlideLook {
            chords: ChordDisplay::Above,
            notation: opal_model::Notation::German,
            ..SlideLook::default()
        };
        assert_eq!(names(&german), ["Hm", "A/C#"]);
        let latin = SlideLook {
            notation: opal_model::Notation::NeoLatin,
            ..german.clone()
        };
        assert_eq!(names(&latin), ["Sim", "La/Do#"]);
        // Hidden chords are left as the file has them.
        let hidden = SlideLook {
            chords: ChordDisplay::Hidden,
            ..german
        };
        assert_eq!(names(&hidden), ["Bm", "A/C#"]);
    }

    #[test]
    fn runs_take_style_fallbacks_and_their_own_marks() {
        let song = item(BE_THOU);
        let styles = ItemStyles::for_item(&song);
        let resolved = song.resolve(None, None).unwrap();
        let slide = Slide::from_resolved(
            &resolved.slides[1],
            &styles.sources(&NoStyles),
            &SlideLook::default(),
        );
        let line = &slide.primary.lines[1];
        assert_eq!(line.text(), "Waking or sleeping, Thy presence my light");
        let presence = line.spans.iter().find(|s| s.text == "presence").unwrap();
        // Italic from the Emphasis snapshot; the run's own colour wins over
        // the style's.
        assert_eq!(presence.style.italic, Some(true));
        assert_eq!(presence.style.colour, Some(Rgba::WHITE));
        let chords: Vec<_> = line.chords.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(chords, ["G", "D"]);
        assert_eq!(
            &line.text()[line.chords[0].at..],
            "sleeping, Thy presence my light"
        );

        // The reference: bold, highlighted and smaller from its style; the
        // second run is raised.
        let reference = resolved.slides.last().unwrap();
        let slide =
            Slide::from_resolved(reference, &styles.sources(&NoStyles), &SlideLook::default());
        let spans = &slide.primary.lines[0].spans;
        assert_eq!(spans[0].style.bold, Some(true));
        assert_eq!(spans[0].style.highlight, Some(Rgba([0, 0, 0, 128])));
        assert!((spans[0].style.size - 0.8).abs() < 1e-6);
        assert_eq!(spans[1].style.script, Script::Super);
        assert!(!spans[1].style.underline);
    }

    #[test]
    fn the_library_style_wins_over_the_snapshot() {
        let song = item(BE_THOU);
        let styles = ItemStyles::for_item(&song);
        let mut emphasis = StyleDefinition::from_item(&item(EMPHASIS)).unwrap();
        emphasis.marks.marks.color = Some("#FF0000".into());
        emphasis.marks.marks.i = None;
        let library: BTreeMap<StyleId, StyleDefinition> = [(emphasis.id, emphasis)].into();
        let resolved = song.resolve(None, None).unwrap();
        let slide = Slide::from_resolved(
            &resolved.slides[0],
            &styles.sources(&library),
            &SlideLook::default(),
        );
        let save = slide.primary.lines[1]
            .spans
            .iter()
            .find(|s| s.text == "save")
            .unwrap();
        assert_eq!(save.style.colour, Some(Rgba([255, 0, 0, 255])));
        // Never a mix: italic is not taken from the snapshot.
        assert_eq!(save.style.italic, None);
    }

    #[test]
    fn theme_overrides_sit_between_the_run_and_the_style() {
        let song = item(BE_THOU);
        let mut styles = ItemStyles::for_item(&song);
        let emphasis = StyleId::parse("0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11").unwrap();
        styles.theme_overrides.insert(
            emphasis,
            Marks {
                u: Some(true),
                color: Some("#00FF00".into()),
                ..Marks::default()
            },
        );
        let resolved = song.resolve(None, None).unwrap();
        let slide = Slide::from_resolved(
            &resolved.slides[1],
            &styles.sources(&NoStyles),
            &SlideLook::default(),
        );
        let presence = slide.primary.lines[1]
            .spans
            .iter()
            .find(|s| s.text == "presence")
            .unwrap();
        assert!(presence.style.underline);
        // The run's own white still wins.
        assert_eq!(presence.style.colour, Some(Rgba::WHITE));
    }

    /// Optional breaks and caps from the item reach the slide.
    #[test]
    fn optional_breaks_and_caps_come_through() {
        use opal_model::text::{Caps as ModelCaps, Line};
        use opal_model::{ResolvedText, TextSource};
        let song = item(AMAZING);
        let styles = ItemStyles::for_item(&song);
        let mut resolved = song.resolve(None, None).unwrap().slides.remove(0);
        resolved.primary = ResolvedText::from_slide(
            None,
            TextSource::Original,
            vec![
                Line::Text("Amazing grace".into()),
                Line::Text("How sweet the sound".into()),
                Line::optional_break(),
                Line::Text("That saved a wretch".into()),
            ],
        );
        let slide =
            Slide::from_resolved(&resolved, &styles.sources(&NoStyles), &SlideLook::default());
        assert_eq!(slide.primary.lines.len(), 3);
        assert_eq!(slide.optional_breaks, [2]);
        let caps = |caps| {
            SpanStyle::from_marks(&Marks {
                caps,
                ..Marks::default()
            })
            .caps
        };
        assert_eq!(caps(Some(ModelCaps::All)), crate::Caps::All);
        assert_eq!(caps(Some(ModelCaps::Small)), crate::Caps::Small);
        assert_eq!(caps(Some(ModelCaps::None)), crate::Caps::Normal);
        assert_eq!(caps(None), crate::Caps::Normal);
    }

    #[test]
    fn a_second_language_becomes_the_secondary_block() {
        let song = item(AMAZING);
        let styles = ItemStyles::for_item(&song);
        let languages = LanguageChoice::two(LanguageTag::from("en"), LanguageTag::from("es"));
        let resolved = song
            .resolve(Some(&VariationId::from("youth")), Some(&languages))
            .unwrap();
        let first = Slide::from_resolved(
            &resolved.slides[0],
            &styles.sources(&NoStyles),
            &SlideLook::default(),
        );
        let secondary = first.secondary.as_ref().unwrap();
        assert_eq!(secondary.lines[0].text(), "Sublime gracia del Señor");
        // Transposed from G to A for the youth variation.
        assert_eq!(secondary.lines[0].chords[0].name, "A");
        // v2 has no Spanish: the second block is left out rather than
        // repeating the English.
        let v2 = resolved
            .slides
            .iter()
            .find(|s| s.section.as_str() == "v2")
            .unwrap();
        let v2 = Slide::from_resolved(v2, &styles.sources(&NoStyles), &SlideLook::default());
        assert!(v2.secondary.is_none());
    }

    #[test]
    fn marks_that_cannot_be_honoured_are_dropped() {
        let style = SpanStyle::from_marks(&Marks {
            color: Some("gold".into()),
            highlight: Some("#12345".into()),
            size: Some(f64::NAN),
            font: Some("   ".into()),
            sup: Some(true),
            sub: Some(true),
            ..Marks::default()
        });
        assert_eq!(style.colour, None);
        assert_eq!(style.highlight, None);
        assert!((style.size - 1.0).abs() < f32::EPSILON);
        assert_eq!(style.font, None);
        assert_eq!(style.script, Script::Super);
        let huge = SpanStyle::from_marks(&Marks {
            size: Some(1e9),
            ..Marks::default()
        });
        assert!((huge.size - SIZE_RANGE.1).abs() < f32::EPSILON);
    }
}
