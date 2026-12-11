//! Text fitting without a GPU: sizes, line breaks and proportions at every
//! aspect ratio and resolution Opal cares about.
//!
//! Everything uses the public-domain test font (Tuffy), so results do not
//! depend on the fonts a machine has installed.
#![allow(
    clippy::cast_precision_loss,
    reason = "screen sizes are small enough to be exact as f32"
)]

use opal_render::text::{BlockKind, LaidOut, TextLayout};
use opal_render::{
    FitMode, FitSpec, Script, SizeGroup, Slide, SlideStyle, Span, TextBlock, TextFrame, TextLine,
};

const TUFFY: &[u8] = include_bytes!("fonts/Tuffy.ttf");

/// Each aspect ratio at 720p and at 4K (the same shape, three times the
/// pixels). Portrait 9:16 is 720 and 2160 pixels wide.
/// A screen's name, and its size at 720p and at 4K.
type Screen = (&'static str, (u32, u32), (u32, u32));

const SCREENS: [Screen; 5] = [
    ("4:3", (960, 720), (2880, 2160)),
    ("16:9", (1280, 720), (3840, 2160)),
    ("16:10", (1152, 720), (3456, 2160)),
    ("32:9", (2560, 720), (7680, 2160)),
    ("9:16", (720, 1280), (2160, 3840)),
];

const SHORT: &str = "Amen";

const VERSE: &str =
    "Be Thou my vision, O Lord of my heart\nNaught be all else to me, save that Thou art";

const LONG: &str = "Amazing grace, how sweet the sound\nThat saved a wretch like me\nI once was lost, but now am found\nWas blind, but now I see\n'Twas grace that taught my heart to fear\nAnd grace my fears relieved\nHow precious did that grace appear\nThe hour I first believed\nThrough many dangers, toils and snares\nI have already come\n'Tis grace hath brought me safe thus far\nAnd grace will lead me home";

fn layout() -> TextLayout {
    let mut text = TextLayout::new();
    assert_eq!(text.register_font(TUFFY.to_vec()), ["Tuffy"]);
    text
}

fn style() -> SlideStyle {
    SlideStyle {
        font_family: "Tuffy".into(),
        font_weight: 900,
        ..SlideStyle::default()
    }
}

fn slide(text: &str) -> Slide {
    Slide {
        primary: TextBlock::plain(text),
        style: style(),
        ..Slide::default()
    }
}

fn span(text: &str, edit: impl FnOnce(&mut Span)) -> Span {
    let mut span = Span::plain(text);
    edit(&mut span);
    span
}

/// The content cases every screen is checked with.
fn cases() -> Vec<(&'static str, Slide)> {
    let mut mixed = slide("");
    mixed.primary.lines = vec![
        TextLine {
            spans: vec![
                Span::plain("Be Thou my "),
                span("vision", |s| s.style.size = 1.6),
                Span::plain(", O Lord of my "),
                span("heart", |s| s.style.size = 0.7),
            ],
            chords: Vec::new(),
        },
        TextLine::plain("Naught be all else to me, save that Thou art"),
    ];
    let mut superscripts = slide("");
    superscripts.primary.lines = vec![TextLine {
        spans: vec![
            Span::plain("Thy word is a lamp unto my feet"),
            span("105", |s| s.style.script = Script::Super),
            Span::plain(" and a light unto my path"),
            span("a", |s| s.style.script = Script::Super),
        ],
        chords: Vec::new(),
    }];
    let mut two = slide("Amazing grace, how sweet the sound\nThat saved a wretch like me");
    two.secondary = Some(TextBlock::plain(
        "Sublime gracia del Señor\nque a mí, pecador, salvó",
    ));
    vec![
        ("short", slide(SHORT)),
        ("verse", slide(VERSE)),
        ("long", slide(LONG)),
        ("mixed sizes", mixed),
        ("superscripts", superscripts),
        ("two languages", two),
    ]
}

fn frame(slide: &Slide) -> TextFrame {
    TextFrame::centred(slide.style.box_width, slide.style.box_height)
}

/// Asserts the laid-out lines are inside the slide's box at `size`.
fn assert_in_box(what: &str, slide: &Slide, laid_out: &LaidOut, (w, h): (u32, u32)) {
    let bounds = laid_out.bounds().expect("Tuffy is registered");
    let (w, h) = (w as f32, h as f32);
    let margin_x = w * (1.0 - slide.style.box_width) / 2.0 - 0.5;
    let margin_y = h * (1.0 - slide.style.box_height) / 2.0 - 0.5;
    assert!(
        bounds.x0 >= margin_x && bounds.x1 <= w - margin_x,
        "{what}: wider than the box: {bounds:?}"
    );
    assert!(
        bounds.y0 >= margin_y && bounds.y1 <= h - margin_y,
        "{what}: taller than the box: {bounds:?}"
    );
}

#[test]
fn proportions_are_the_same_at_720p_and_4k_on_every_screen() {
    let mut text = layout();
    for (name, slide) in cases() {
        for (screen, small, large) in SCREENS {
            let what = format!("{name} on {screen}");
            let a = text.lay_out(&slide, small.0, small.1);
            let b = text.lay_out(&slide, large.0, large.1);
            assert!(!a.fit().overflows, "{what}: {:?}", a.fit());
            assert_in_box(&format!("{what} at 720p"), &slide, &a, small);
            assert_in_box(&format!("{what} at 4K"), &slide, &b, large);
            // The same words on the same lines...
            assert_eq!(a.lines(), b.lines(), "{what}");
            // ...at the same size relative to the screen...
            assert_eq!(a.fit(), b.fit(), "{what}");
            let k = large.1 as f32 / small.1 as f32;
            assert!(
                (b.font_size() / a.font_size() - k).abs() < 1e-4,
                "{what}: {} vs {}",
                a.font_size(),
                b.font_size()
            );
            // ...in the same place.
            let (pa, pb) = (a.bounds().unwrap(), b.bounds().unwrap());
            for (x, y) in [
                (pa.x0, pb.x0),
                (pa.y0, pb.y0),
                (pa.x1, pb.x1),
                (pa.y1, pb.y1),
            ] {
                assert!((x * k - y).abs() < 0.02 * k, "{what}: {pa:?} vs {pb:?}");
            }
            let (ra, rb) = (a.runs(), b.runs());
            assert_eq!(ra.len(), rb.len(), "{what}");
            for (ra, rb) in ra.iter().zip(&rb) {
                assert_eq!(ra.text, rb.text, "{what}");
                assert!(
                    (ra.x0 * k - rb.x0).abs() < 0.02 * k,
                    "{what}: {ra:?} {rb:?}"
                );
                assert!((ra.baseline * k - rb.baseline).abs() < 0.02 * k, "{what}");
            }
        }
    }
}

#[test]
fn long_lyrics_shrink_and_short_ones_keep_their_size() {
    let mut text = layout();
    for (screen, size, _) in SCREENS {
        let short = text.lay_out(&slide(SHORT), size.0, size.1);
        assert!(
            (short.fit().font_size - style().font_size).abs() < 1e-6,
            "{screen}: {:?}",
            short.fit()
        );
        let long = text.lay_out(&slide(LONG), size.0, size.1);
        assert!(long.fit().font_size < style().font_size, "{screen}");
        // Shrinking stops close to the edge of the box: a little larger
        // would not fit.
        let bounds = long.bounds().unwrap();
        let room_x = size.0 as f32 * style().box_width;
        let room_y = size.1 as f32 * style().box_height;
        assert!(
            bounds.height() > room_y * 0.95 || bounds.width() > room_x * 0.95,
            "{screen}: {bounds:?} in {room_x} × {room_y}"
        );
    }
}

/// The lines of each paragraph the author wrote, as laid out.
fn paragraphs(laid_out: &LaidOut, source: &str) -> Vec<Vec<String>> {
    let lines: Vec<String> = laid_out
        .lines()
        .into_iter()
        .filter(|(kind, _)| *kind == BlockKind::Primary)
        .map(|(_, line)| line)
        .collect();
    let mut out = Vec::new();
    let mut lines = lines.into_iter();
    for paragraph in source.lines() {
        let mut parts: Vec<String> = Vec::new();
        while parts.join(" ") != paragraph {
            parts.push(lines.next().expect("every paragraph is laid out"));
        }
        out.push(parts);
    }
    out
}

/// At 4:3 the lyric's first line wrapped and
/// left one word on its own ("heart"). Balanced breaks share the words out.
#[test]
fn balanced_breaks_fix_the_4_3_orphan() {
    let mut text = layout();
    let mut greedy = slide(VERSE);
    greedy.style.fit.balance = false;
    let balanced = slide(VERSE);
    for (w, h) in [(1024, 768), (960, 720), (2880, 2160)] {
        let before = paragraphs(&text.lay_out(&greedy, w, h), VERSE);
        assert_eq!(
            before[0],
            ["Be Thou my vision, O Lord of my", "heart"],
            "the orphan this test guards against"
        );
        let after = paragraphs(&text.lay_out(&balanced, w, h), VERSE);
        assert_eq!(after[0], ["Be Thou my vision,", "O Lord of my heart"]);
        for (b, a) in before.iter().zip(&after) {
            assert_eq!(b.len(), a.len(), "balancing never adds lines");
            assert!(
                a.last().unwrap().contains(' '),
                "no lone word on a last line: {a:?}"
            );
        }
    }
}

#[test]
fn balancing_keeps_typed_line_breaks_and_never_overflows() {
    let mut text = layout();
    for (name, slide) in cases() {
        let mut greedy = slide.clone();
        greedy.style.fit.balance = false;
        for (screen, size, _) in SCREENS {
            let what = format!("{name} on {screen}");
            let balanced = text.lay_out(&slide, size.0, size.1);
            let plain = text.lay_out(&greedy, size.0, size.1);
            assert_in_box(&what, &slide, &balanced, size);
            // Same size and same number of lines: balancing only moves
            // words between the lines of a paragraph.
            assert_eq!(balanced.fit(), plain.fit(), "{what}");
            assert_eq!(balanced.lines().len(), plain.lines().len(), "{what}");
            let source = slide.primary.text();
            let ps = paragraphs(&balanced, &source);
            assert_eq!(ps.len(), slide.primary.lines.len(), "{what}");
        }
    }
}

#[test]
fn fill_grows_to_the_box_and_fixed_never_changes() {
    let mut text = layout();
    let mut fill = slide("Grace");
    fill.style.fit = FitSpec {
        mode: FitMode::Fill,
        max_size: 0.5,
        ..FitSpec::default()
    };
    let mut fixed = slide(LONG);
    fixed.style.fit.mode = FitMode::Fixed;
    for (screen, size, _) in SCREENS {
        let grown = text.lay_out(&fill, size.0, size.1);
        assert!(grown.fit().font_size > style().font_size, "{screen}");
        assert!(grown.fit().font_size <= 0.5 + 1e-6, "{screen}");
        assert_in_box(screen, &fill, &grown, size);

        let laid_out = text.lay_out(&fixed, size.0, size.1);
        assert!((laid_out.fit().font_size - style().font_size).abs() < 1e-6);
        assert!(
            laid_out.fit().overflows,
            "{screen}: twelve lines at 7.5 % overflow"
        );
        assert!(!laid_out.fit().below_min, "fixed text has no minimum");
        assert!(laid_out.fit().fits_at < style().font_size);
    }
}

/// The theme editor warns when text would need to be smaller than its minimum.
/// That depends on the screen's shape, never on its resolution.
#[test]
fn text_below_its_minimum_is_reported() {
    let mut text = layout();
    let mut slide = slide(LONG);
    slide.style.fit.min_size = 0.06;
    let mut reported = Vec::new();
    for (screen, small, large) in SCREENS {
        let a = text.fit(&slide, &frame(&slide), small.0, small.1);
        let b = text.fit(&slide, &frame(&slide), large.0, large.1);
        assert_eq!(a, b, "{screen}");
        if a.below_min {
            assert!(a.overflows, "{screen}");
            assert!((a.font_size - 0.06).abs() < 1e-6, "drawn at the minimum");
            assert!(a.fits_at < 0.06, "{screen}: {a:?}");
            reported.push(screen);
        } else {
            assert!(a.font_size >= 0.06 - 1e-6, "{screen}: {a:?}");
        }
    }
    // Twelve lines need under 6 % even on the widest screen; the verse
    // fits at its full size everywhere.
    assert_ne!(reported, Vec::<&str>::new());
    let verse = slide_with_min(VERSE, 0.05);
    for (screen, size, _) in SCREENS {
        let fit = text.fit(&verse, &frame(&verse), size.0, size.1);
        assert!(!fit.below_min && !fit.overflows, "{screen}: {fit:?}");
    }
}

fn slide_with_min(text: &str, min_size: f32) -> Slide {
    let mut s = slide(text);
    s.style.fit.min_size = min_size;
    s
}

#[test]
fn an_item_shares_one_size() {
    let mut text = layout();
    let mut slides = vec![slide(SHORT), slide(VERSE), slide(LONG)];
    for (screen, size, _) in SCREENS {
        let f = frame(&slides[0]);
        let alone: Vec<f32> = slides
            .iter()
            .map(|s| text.fit(s, &f, size.0, size.1).font_size)
            .collect();
        let together = text.fit_together(&slides, &f, size.0, size.1);
        let smallest = alone.iter().copied().fold(f32::INFINITY, f32::min);
        assert!((together.font_size - smallest).abs() < 1e-6, "{screen}");
        assert!(
            alone[0] > smallest,
            "{screen}: the short slide fits larger alone"
        );
    }
    SizeGroup::share(&mut slides);
    for (screen, size, _) in SCREENS {
        let sizes: Vec<f32> = slides
            .iter()
            .map(|s| text.lay_out(s, size.0, size.1).font_size())
            .collect();
        assert!(
            sizes.windows(2).all(|p| (p[0] - p[1]).abs() < 1e-3),
            "{screen}: {sizes:?}"
        );
        for s in &slides {
            assert_in_box(screen, s, &text.lay_out(s, size.0, size.1), size);
        }
    }
    // The group is part of what a slide looks like.
    let alone = slide(SHORT);
    assert_ne!(alone.cache_key(), slides[0].cache_key());
}

#[test]
fn text_in_a_frame_stays_in_the_frame() {
    let mut text = layout();
    let slide = slide(VERSE);
    // A lower-third box.
    let frame = TextFrame {
        x: 0.05,
        y: 0.7,
        width: 0.9,
        height: 0.25,
        vertical: opal_render::VerticalAlign::Bottom,
    };
    for (screen, size, _) in SCREENS {
        let laid_out = text.lay_out_in(&slide, &frame, size.0, size.1);
        let b = laid_out.bounds().unwrap();
        let (w, h) = (size.0 as f32, size.1 as f32);
        assert!(b.x0 >= frame.x * w - 0.5 && b.x1 <= (frame.x + frame.width) * w + 0.5);
        assert!(b.y0 >= frame.y * h - 0.5, "{screen}: {b:?}");
        assert!(
            b.y1 <= (frame.y + frame.height) * h + 0.5,
            "{screen}: {b:?}"
        );
        // Bottom-aligned: close to the bottom of the box.
        let bottom = (frame.y + frame.height) * h;
        assert!(bottom - b.y1 < laid_out.font_size(), "{screen}: {b:?}");
    }
}
