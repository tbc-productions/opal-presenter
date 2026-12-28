//! Embedded, bundled and missing fonts, without a GPU.

use opal_render::text::TextLayout;
use opal_render::{FontError, FontOrigin, FontScope, Slide, SlideStyle, Span, TextBlock, TextLine};

const TUFFY: &[u8] = include_bytes!("fonts/Tuffy.ttf");
const NOTO_REGULAR: &[u8] = include_bytes!("../fonts/NotoSans-Regular.ttf");
const NOTO_BOLD: &[u8] = include_bytes!("../fonts/NotoSans-Bold.ttf");

fn slide(text: &str, family: &str, scope: Option<FontScope>) -> Slide {
    Slide {
        primary: TextBlock::plain(text),
        style: SlideStyle {
            font_family: family.into(),
            font_weight: 400,
            ..SlideStyle::default()
        },
        font_scope: scope,
        ..Slide::default()
    }
}

fn width(text: &mut TextLayout, slide: &Slide) -> f32 {
    text.lay_out(slide, 1920, 1080).bounds().unwrap().width()
}

/// Two themes each embed a different file under the same family name. Each
/// sees only its own, and a slide with no theme sees neither.
#[test]
fn embedded_fonts_are_scoped_to_their_theme() {
    let mut text = TextLayout::new();
    let (a, b) = (FontScope(1), FontScope(2));
    // Both files call themselves "Noto Sans"; the bold one is wider.
    assert_eq!(text.embed_font(a, NOTO_BOLD.to_vec()).unwrap(), "Noto Sans");
    assert_eq!(
        text.embed_font(b, NOTO_REGULAR.to_vec()).unwrap(),
        "Noto Sans"
    );
    // Loading again is harmless.
    assert_eq!(
        text.embed_font(b, NOTO_REGULAR.to_vec()).unwrap(),
        "Noto Sans"
    );

    let line = "Be Thou my vision, O Lord of my heart";
    let in_a = slide(line, "Noto Sans", Some(a));
    let in_b = slide(line, "Noto Sans", Some(b));
    let outside = slide(line, "Noto Sans", None);
    let (wa, wb, wo) = (
        width(&mut text, &in_a),
        width(&mut text, &in_b),
        width(&mut text, &outside),
    );
    assert!(
        wa > wb * 1.03,
        "scope a draws with its bold file: {wa} vs {wb}"
    );
    assert!((wb - wo).abs() < 0.5, "same file as the bundled regular");

    let report = |text: &mut TextLayout, slide: &Slide| {
        let laid_out = text.lay_out(slide, 1920, 1080);
        text.font_report(slide, &laid_out)
    };
    let ra = report(&mut text, &in_a);
    assert_eq!(ra.used.len(), 1, "{ra:?}");
    let used = ra.used.iter().next().unwrap();
    assert_eq!(
        (used.family.as_str(), used.origin),
        ("Noto Sans", FontOrigin::Embedded)
    );
    assert!(ra.missing.is_empty() && ra.is_portable());
    let ro = report(&mut text, &outside);
    assert_eq!(ro.used.iter().next().unwrap().origin, FontOrigin::Bundled);
    assert!(ro.is_portable());
}

#[test]
fn a_missing_family_falls_back_and_is_reported() {
    let mut text = TextLayout::new();
    let mut s = slide("Grace", "No Such Font Anywhere", None);
    s.primary.lines.push(TextLine {
        spans: vec![Span {
            text: "upon grace".into(),
            style: opal_render::SpanStyle {
                font: Some("Another Missing Font".into()),
                ..Default::default()
            },
        }],
        chords: Vec::new(),
    });
    let laid_out = text.lay_out(&s, 1280, 720);
    assert!(laid_out.bounds().is_some(), "text still renders");
    let report = text.font_report(&s, &laid_out);
    assert_eq!(
        report
            .missing
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["Another Missing Font", "No Such Font Anywhere"]
    );
    // The bundled fallback drew it, so it looks the same everywhere.
    assert!(
        report
            .used
            .iter()
            .all(|f| f.origin == FontOrigin::Bundled && f.family == "Inter"),
        "{report:?}"
    );
}

#[test]
fn a_missing_glyph_falls_back_to_a_bundled_font() {
    let mut text = TextLayout::new();
    assert_eq!(text.register_font(TUFFY.to_vec()), ["Tuffy"]);
    // Tuffy has Latin, Greek and Cyrillic, but not Vietnamese's stacked
    // accents (ệ, U+1EC7).
    let s = slide("Ân điển Chúa Việt Nam", "Tuffy", None);
    let laid_out = text.lay_out(&s, 1280, 720);
    let report = text.font_report(&s, &laid_out);
    let families: Vec<_> = report
        .used
        .iter()
        .map(|f| (f.family.as_str(), f.origin))
        .collect();
    assert!(
        families.contains(&("Tuffy", FontOrigin::Registered)),
        "{families:?}"
    );
    assert!(
        families.contains(&("Inter", FontOrigin::Bundled)),
        "{families:?}"
    );
    assert!(
        !report.is_portable(),
        "Tuffy is neither embedded nor bundled"
    );
    assert!(report.missing.is_empty());
}

#[test]
fn files_that_are_not_fonts_are_refused() {
    let mut text = TextLayout::new();
    assert_eq!(
        text.embed_font(FontScope(3), b"not a font".to_vec()),
        Err(FontError::Unreadable)
    );
}

/// A file that calls its font something other than the name inside it
/// (a presentation's "Tuffy Heavy" for a face of "Tuffy") is found by
/// that name too, in its own scope only.
#[test]
fn an_embedded_font_is_found_by_the_name_its_file_gives_it() {
    let mut text = TextLayout::new();
    let (a, b) = (FontScope(11), FontScope(12));
    text.embed_font_as(a, TUFFY.to_vec(), "Tuffy Heavy")
        .unwrap();
    // Again, and under the name it has anyway, changes nothing.
    text.embed_font_as(a, TUFFY.to_vec(), "Tuffy Heavy")
        .unwrap();
    text.embed_font_as(a, TUFFY.to_vec(), "tuffy").unwrap();
    assert!(text.has_family("Tuffy Heavy", Some(a)));
    assert!(!text.has_family("Tuffy Heavy", Some(b)));
    assert!(!text.has_family("Tuffy Heavy", None));

    let line = "Be Thou my vision, O Lord of my heart";
    let named = slide(line, "Tuffy Heavy", Some(a));
    let laid_out = text.lay_out(&named, 1920, 1080);
    let report = text.font_report(&named, &laid_out);
    assert!(report.missing.is_empty(), "{report:?}");
    assert_eq!(
        report.used.iter().next().unwrap().origin,
        FontOrigin::Embedded
    );
    // What isn't a font is refused.
    assert!(
        text.embed_font_as(a, b"not a font".to_vec(), "Nothing")
            .is_err()
    );
}
