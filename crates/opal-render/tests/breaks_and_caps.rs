//! Words that flow onto more slides, and all caps / small caps, without a
//! GPU. The words are made-up filler.

use opal_render::text::{BlockKind, TextLayout};
use opal_render::{
    Caps, Chord, ChordDisplay, FitMode, Slide, SlideStyle, Span, SpanStyle, TextBlock, TextFrame,
    TextLine,
};

const TUFFY: &[u8] = include_bytes!("fonts/Tuffy.ttf");

const TWELVE: &str = "Paper boats along the river\nCarry lanterns through the reeds\nMorning finds the meadow singing\nEvery field is sown with seeds\nClouds are folding over hilltops\nKettles hum on kitchen shelves\nBicycles lean on the fences\nGardens tidy up themselves\nSwallows trace the evening edges\nHarbour bells begin to ring\nWindow boxes full of thyme\nEveryone has songs to sing";

const FOUR: &str = "Paper boats along the river\nCarry lanterns home\nMorning finds the meadow\nEvery field is sown";

const WIDE: (u32, u32) = (1920, 1080);
const TALL: (u32, u32) = (1080, 1920);
const SQUARE: (u32, u32) = (1440, 1080);

fn layout() -> TextLayout {
    let mut text = TextLayout::new();
    assert_eq!(text.register_font(TUFFY.to_vec()), ["Tuffy"]);
    text
}

fn slide(text: &str, min_size: f32, breaks: &[usize]) -> Slide {
    let mut slide = Slide {
        primary: TextBlock::plain(text),
        style: SlideStyle {
            font_family: "Tuffy".into(),
            font_weight: 900,
            ..SlideStyle::default()
        },
        optional_breaks: breaks.to_vec(),
        ..Slide::default()
    };
    slide.style.fit.min_size = min_size;
    slide
}

fn frame(slide: &Slide) -> TextFrame {
    TextFrame::centred(slide.style.box_width, slide.style.box_height)
}

fn line_counts(pieces: &[Slide]) -> Vec<usize> {
    pieces.iter().map(|p| p.primary.lines.len()).collect()
}

/// Whether `piece` fits `f` at its style's size on every one of `sizes`.
fn at_full_size(text: &mut TextLayout, piece: &Slide, f: &TextFrame, sizes: &[(u32, u32)]) -> bool {
    sizes.iter().all(|&(w, h)| {
        let fit = text.fit(piece, f, w, h);
        !fit.overflows && !fit.below_min && fit.font_size >= piece.style.font_size * 0.999
    })
}

#[test]
fn a_slide_that_fits_at_its_size_is_not_split() {
    let mut text = layout();
    let s = slide(FOUR, 0.02, &[2]);
    let pieces = text.split_to_fit(&s, &frame(&s), &[WIDE]);
    assert_eq!(line_counts(&pieces), [4]);
    assert_eq!(pieces[0].primary, s.primary);
    assert_eq!(text.flow_cuts(&s, &frame(&s), &[WIDE]), Vec::<usize>::new());
}

/// Twelve lines would have to shrink to fit. Splitting comes first: one
/// split lets both parts keep their size, and of the three breaks, the
/// middle gives the most even parts.
#[test]
fn splitting_comes_before_shrinking() {
    let mut text = layout();
    let s = slide(TWELVE, 0.02, &[4, 6, 8]);
    let f = frame(&s);
    let whole = text.fit(&s, &f, WIDE.0, WIDE.1);
    assert!(
        !whole.overflows && whole.font_size < s.style.font_size,
        "it could shrink"
    );
    let pieces = text.split_to_fit(&s, &f, &[WIDE]);
    assert_eq!(line_counts(&pieces), [6, 6]);
    for piece in &pieces {
        assert!(at_full_size(&mut text, piece, &f, &[WIDE]));
    }
    // The breaks not used stay with their piece, renumbered.
    assert_eq!(pieces[0].optional_breaks, [4]);
    assert_eq!(pieces[1].optional_breaks, [2]);
}

/// When the optional breaks alone make everything fit, the slide is cut
/// only there, even where cutting between lines would be more even.
#[test]
fn optional_breaks_win_over_line_splits() {
    let mut text = layout();
    let f = frame(&slide(TWELVE, 0.02, &[]));
    for at in 4..=8 {
        let s = slide(TWELVE, 0.02, &[at]);
        let cuts = text.flow_cuts(&s, &f, &[WIDE]);
        let pieces = text.split_to_fit(&s, &f, &[WIDE]);
        if pieces
            .iter()
            .all(|p| at_full_size(&mut text, p, &f, &[WIDE]))
            && pieces.len() == 2
        {
            assert_eq!(cuts, [at], "the break at {at}");
        } else {
            // The break doesn't make both halves fit: then lines are cut
            // too, but the break is still one of the cuts.
            assert!(cuts.contains(&at), "the break at {at}: {cuts:?}");
        }
    }
}

/// Without breaks, a slide is cut between lines into as few parts as fit,
/// with the lines spread evenly.
#[test]
fn lines_split_evenly() {
    let mut text = layout();
    let s = slide(TWELVE, 0.02, &[]);
    let f = frame(&s);
    let pieces = text.split_to_fit(&s, &f, &[WIDE]);
    assert_eq!(line_counts(&pieces), [6, 6]);
    for piece in &pieces {
        assert!(at_full_size(&mut text, piece, &f, &[WIDE]));
    }
    // Six lines in a box that holds four become three and three, not
    // five and one.
    let mut six = slide(
        &TWELVE.lines().take(6).collect::<Vec<_>>().join("\n"),
        0.02,
        &[],
    );
    six.style.box_height *= 0.45;
    let small = frame(&six);
    let pieces = text.split_to_fit(&six, &small, &[WIDE]);
    assert_eq!(line_counts(&pieces), [3, 3]);
    for piece in &pieces {
        assert!(at_full_size(&mut text, piece, &small, &[WIDE]));
    }
}

/// A part between breaks that still doesn't fit is cut between its lines;
/// the rest stay as the breaks have them.
#[test]
fn breaks_then_lines() {
    let mut text = layout();
    let s = slide(TWELVE, 0.02, &[2]);
    let f = frame(&s);
    let pieces = text.split_to_fit(&s, &f, &[WIDE]);
    assert_eq!(line_counts(&pieces), [2, 5, 5]);
    for piece in &pieces {
        assert!(at_full_size(&mut text, piece, &f, &[WIDE]));
    }
}

/// A line too long for the box on its own gets a slide of its own and
/// shrinks; the lines around it keep their size.
#[test]
fn a_long_single_line_shrinks() {
    let mut text = layout();
    let long = format!("{TWELVE}\n{TWELVE}").replace('\n', " and ");
    let s = slide(&format!("Paper boats\n{long}\nCarry lanterns"), 0.02, &[]);
    let f = frame(&s);
    let pieces = text.split_to_fit(&s, &f, &[WIDE]);
    assert_eq!(line_counts(&pieces), [1, 1, 1]);
    assert!(at_full_size(&mut text, &pieces[0], &f, &[WIDE]));
    assert!(at_full_size(&mut text, &pieces[2], &f, &[WIDE]));
    let fit = text.fit(&pieces[1], &f, WIDE.0, WIDE.1);
    assert!(
        fit.font_size < s.style.font_size && !fit.overflows,
        "{fit:?}"
    );
    // A single line alone is never cut.
    let one = slide(&long, 0.02, &[]);
    assert_eq!(text.flow_cuts(&one, &f, &[WIDE]), Vec::<usize>::new());
}

/// The same parts go to every output, so a split needed on a portrait
/// screen also applies to the wide one, and every part fits both.
#[test]
fn outputs_of_different_shapes_get_the_same_parts() {
    let mut text = layout();
    for breaks in [&[3, 6, 9][..], &[]] {
        let s = slide(TWELVE, 0.02, breaks);
        let f = frame(&s);
        let wide = text.split_to_fit(&s, &f, &[WIDE]);
        assert_eq!(line_counts(&wide), [6, 6]);
        let all = text.split_to_fit(&s, &f, &[WIDE, TALL, SQUARE]);
        assert!(all.len() > wide.len(), "{:?}", line_counts(&all));
        for piece in &all {
            assert!(at_full_size(&mut text, piece, &f, &[WIDE, TALL, SQUARE]));
        }
        // The order outputs are listed in makes no difference.
        let again = text.split_to_fit(&s, &f, &[TALL, SQUARE, WIDE]);
        assert_eq!(line_counts(&again), line_counts(&all));
    }
}

#[test]
fn fixed_text_splits_when_it_overflows() {
    let mut text = layout();
    let mut s = slide(TWELVE, 0.02, &[4, 8]);
    s.style.fit.mode = FitMode::Fixed;
    let pieces = text.split_to_fit(&s, &frame(&s), &[WIDE]);
    assert_eq!(line_counts(&pieces), [4, 8]);
    // Fixed text at half the height: even a line a slide overflows, so
    // each line goes alone and overflows.
    let mut impossible = slide(TWELVE, 0.02, &[]);
    impossible.style.font_size = 0.5;
    impossible.style.fit.mode = FitMode::Fixed;
    let pieces = text.split_to_fit(&impossible, &frame(&impossible), &[WIDE]);
    assert_eq!(line_counts(&pieces), [1; 12]);
}

#[test]
fn the_second_language_keeps_its_lines() {
    let mut text = layout();
    for breaks in [&[6][..], &[]] {
        let mut s = slide(TWELVE, 0.02, breaks);
        s.secondary = Some(TextBlock::plain(
            &(1..=12)
                .map(|i| format!("línea {i}"))
                .collect::<Vec<_>>()
                .join("\n"),
        ));
        let pieces = text.split_to_fit(&s, &frame(&s), &[WIDE]);
        assert!(pieces.len() >= 2, "{:?}", line_counts(&pieces));
        let mut next = 1;
        for piece in &pieces {
            let second = piece.secondary.as_ref().unwrap().text();
            assert!(second.starts_with(&format!("línea {next}\n")), "{second}");
            next += piece.primary.lines.len();
        }
    }
}

/// With one size across the item, the parts of a split slide count as
/// slides of the item: everything shares the size the parts allow, which is
/// the item's usual size rather than the long slide's shrunken one.
#[test]
fn one_size_items_count_the_parts() {
    let mut text = layout();
    let slides = vec![
        slide(
            "Paper boats along the river\nCarry lanterns home",
            0.02,
            &[],
        ),
        slide(FOUR, 0.02, &[2]),
        slide(TWELVE, 0.02, &[6]),
    ];
    let f = frame(&slides[0]);
    let separate = text.split_item(&slides, &f, &[WIDE], false);
    assert_eq!(separate.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1, 2]);
    assert!(separate.iter().flatten().all(|s| s.size_group.is_none()));
    let shared = text.split_item(&slides, &f, &[WIDE], true);
    assert_eq!(shared.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1, 2]);
    let sizes: Vec<f32> = shared
        .iter()
        .flatten()
        .map(|s| text.lay_out(s, WIDE.0, WIDE.1).font_size())
        .collect();
    for size in &sizes {
        assert!((size - 0.075 * 1080.0).abs() < 0.1, "{sizes:?}");
    }
}

fn caps_slide(text: &str, caps: Caps, family: &str, language: Option<&str>) -> Slide {
    Slide {
        primary: TextBlock {
            lines: vec![TextLine {
                spans: vec![Span {
                    text: text.into(),
                    style: SpanStyle {
                        caps,
                        ..SpanStyle::default()
                    },
                }],
                chords: Vec::new(),
            }],
            language: language.map(str::to_owned),
        },
        style: SlideStyle {
            font_family: family.into(),
            font_weight: 400,
            ..SlideStyle::default()
        },
        ..Slide::default()
    }
}

fn first_line(text: &mut TextLayout, slide: &Slide) -> String {
    let laid_out = text.lay_out(slide, WIDE.0, WIDE.1);
    laid_out
        .lines()
        .into_iter()
        .find(|(kind, _)| *kind == BlockKind::Primary)
        .unwrap()
        .1
}

#[test]
fn all_caps_follow_the_language() {
    let mut text = layout();
    let english = caps_slide("istanbul is in turkey", Caps::All, "Tuffy", Some("en"));
    assert_eq!(first_line(&mut text, &english), "ISTANBUL IS IN TURKEY");
    let turkish = caps_slide("istanbul", Caps::All, "Tuffy", Some("tr"));
    assert_eq!(first_line(&mut text, &turkish), "İSTANBUL");
    let greek = caps_slide("Δόξα", Caps::All, "Tuffy", Some("el"));
    assert_eq!(first_line(&mut text, &greek), "ΔΟΞΑ");
}

/// Tuffy has no small capitals, so they are made from smaller capitals;
/// Noto Sans has its own, so the text is left to the font.
#[test]
fn small_caps_use_the_fonts_own_or_are_made_up() {
    let mut text = layout();
    let made_up = caps_slide("Holy Spirit", Caps::Small, "Tuffy", None);
    let laid_out = text.lay_out(&made_up, WIDE.0, WIDE.1);
    assert_eq!(first_line(&mut text, &made_up), "HOLY SPIRIT");
    let runs = laid_out.runs();
    let big = runs.iter().map(|r| r.font_size).fold(0.0, f32::max);
    let small = runs
        .iter()
        .map(|r| r.font_size)
        .fold(f32::INFINITY, f32::min);
    assert!(
        (small / big - opal_render::caps::SYNTHETIC_SMALL_CAPS).abs() < 0.01,
        "{runs:?}"
    );

    let real = caps_slide("Holy Spirit", Caps::Small, "Noto Sans", None);
    let plain = caps_slide("Holy Spirit", Caps::Normal, "Noto Sans", None);
    assert_eq!(
        first_line(&mut text, &real),
        "Holy Spirit",
        "the font does it"
    );
    let width = |text: &mut TextLayout, s: &Slide| {
        text.lay_out(s, WIDE.0, WIDE.1).bounds().unwrap().width()
    };
    let (w_real, w_plain) = (width(&mut text, &real), width(&mut text, &plain));
    assert!(
        (w_real - w_plain).abs() > 1.0,
        "small capitals are different glyphs: {w_real} vs {w_plain}"
    );
    let runs = text.lay_out(&real, WIDE.0, WIDE.1).runs();
    assert!(
        runs.windows(2)
            .all(|p| (p[0].font_size - p[1].font_size).abs() < 1e-4)
    );
}

/// Chords stay over their letters when casing changes the text's length.
#[test]
fn chords_follow_cased_text() {
    let mut text = layout();
    let mut s = caps_slide("großer Gott", Caps::All, "Tuffy", Some("de"));
    s.chords = ChordDisplay::Above;
    // Before the "G" of "Gott": byte 8 of "großer Gott" (ß is two bytes).
    s.primary.lines[0].chords = vec![Chord {
        at: 8,
        name: "D".into(),
    }];
    let laid_out = text.lay_out(&s, WIDE.0, WIDE.1);
    assert_eq!(first_line(&mut text, &s), "GROSSER GOTT");
    let chord = &laid_out.chords()[0];
    let run = &laid_out.runs()[0];
    // "GROSSER " is 8 of the 12 characters: the chord sits two thirds of
    // the way along, roughly.
    let along = (chord.anchor_x - run.x0) / (run.x1 - run.x0);
    assert!((0.55..0.75).contains(&along), "{along}");
}
