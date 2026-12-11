//! A theme's own text settings on a real GPU: a shadow with its own
//! colour, offset and blur, letter spacing and justified lines. These check
//! properties of the pictures rather than golden images.
//!
//! Machines without a GPU adapter skip these tests with a message.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "pixel arithmetic on small test images"
)]

use std::sync::{Mutex, OnceLock};

use opal_render::{
    FitMode, FitSpec, GpuError, HeadlessError, HeadlessRenderer, Rgba, RgbaImage, ShadowStyle,
    Slide, SlideStyle, TextAlign,
};

const TUFFY: &[u8] = include_bytes!("fonts/Tuffy.ttf");

const SIZE: (u32, u32) = (320, 180);

fn renderer() -> Option<&'static Mutex<HeadlessRenderer>> {
    static RENDERER: OnceLock<Option<Mutex<HeadlessRenderer>>> = OnceLock::new();
    RENDERER
        .get_or_init(|| match HeadlessRenderer::new() {
            Ok(mut renderer) => {
                assert_eq!(renderer.register_font(TUFFY.to_vec()), ["Tuffy"]);
                Some(Mutex::new(renderer))
            }
            Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
                eprintln!(
                    "SKIPPED: text style tests need a GPU adapter and none was found ({why})"
                );
                None
            }
            Err(error) => panic!("GPU set-up failed: {error}"),
        })
        .as_ref()
}

fn draw(text: &str, style: SlideStyle) -> Option<RgbaImage> {
    let renderer = renderer()?;
    let mut renderer = renderer
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let slide = Slide {
        style,
        ..Slide::from_text(text)
    };
    Some(renderer.render_slide(&slide, SIZE.0, SIZE.1).unwrap())
}

/// Tuffy at a fixed size with no shadow or outline: only what a test sets
/// changes the picture.
fn plain() -> SlideStyle {
    SlideStyle {
        font_family: "Tuffy".into(),
        font_weight: 700,
        font_size: 0.12,
        shadow_offset: 0.0,
        outline_width: 0.0,
        fit: FitSpec {
            mode: FitMode::Fixed,
            balance: false,
            ..FitSpec::default()
        },
        ..SlideStyle::default()
    }
}

fn pixel(image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * image.width + x) * 4) as usize;
    image.pixels[at..at + 4].try_into().unwrap()
}

/// Pixels that are clearly red: the shadow's colour, not the white text or
/// the black background.
fn reddish(image: &RgbaImage) -> usize {
    (0..image.height)
        .flat_map(|y| (0..image.width).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let [r, g, b, _] = pixel(image, x, y);
            r > 80 && r > g.saturating_add(40) && r > b.saturating_add(40)
        })
        .count()
}

/// Columns with any lit pixel in rows `top..bottom`: the leftmost and
/// rightmost.
fn lit_span(image: &RgbaImage, top: u32, bottom: u32) -> Option<(u32, u32)> {
    let lit: Vec<u32> = (0..image.width)
        .filter(|&x| (top..bottom).any(|y| pixel(image, x, y)[1] > 128))
        .collect();
    Some((*lit.first()?, *lit.last()?))
}

/// Rows with any lit pixel: the first and last.
fn lit_rows(image: &RgbaImage) -> Option<(u32, u32)> {
    let lit: Vec<u32> = (0..image.height)
        .filter(|&y| (0..image.width).any(|x| pixel(image, x, y)[1] > 128))
        .collect();
    Some((*lit.first()?, *lit.last()?))
}

const RED: Rgba = Rgba([230, 20, 20, 255]);

#[test]
fn a_theme_shadow_has_its_own_colour_and_offset() {
    let Some(without) = draw("Grace", plain()) else {
        return;
    };
    assert_eq!(reddish(&without), 0, "no shadow, no red");

    let hard = ShadowStyle {
        x: 0.08,
        y: 0.08,
        blur: 0.0,
        colour: RED,
    };
    let with = draw(
        "Grace",
        SlideStyle {
            shadow: Some(hard),
            ..plain()
        },
    )
    .unwrap();
    assert!(reddish(&with) > 50, "a red shadow shows red");

    // Offset up and to the left, the red shows above the text's top row.
    let (top, _) = lit_rows(&without).unwrap();
    let up = draw(
        "Grace",
        SlideStyle {
            shadow: Some(ShadowStyle {
                x: -0.15,
                y: -0.15,
                ..hard
            }),
            ..plain()
        },
    )
    .unwrap();
    let red_above = (0..top)
        .flat_map(|y| (0..up.width).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let [r, g, _, _] = pixel(&up, x, y);
            r > 80 && r > g.saturating_add(40)
        })
        .count();
    assert!(
        red_above > 0,
        "a shadow offset upwards shows above the text"
    );
}

#[test]
fn a_soft_shadow_spreads_further_than_a_hard_one() {
    let hard = ShadowStyle {
        x: 0.05,
        y: 0.05,
        blur: 0.0,
        colour: RED,
    };
    let Some(sharp) = draw(
        "Grace",
        SlideStyle {
            shadow: Some(hard),
            ..plain()
        },
    ) else {
        return;
    };
    let soft = draw(
        "Grace",
        SlideStyle {
            shadow: Some(ShadowStyle { blur: 0.2, ..hard }),
            ..plain()
        },
    )
    .unwrap();
    let touched = |image: &RgbaImage| {
        (0..image.height)
            .flat_map(|y| (0..image.width).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let [r, g, _, _] = pixel(image, x, y);
                r > g.saturating_add(8)
            })
            .count()
    };
    assert!(
        touched(&soft) > touched(&sharp) * 5 / 4,
        "blur reaches more pixels ({} against {})",
        touched(&soft),
        touched(&sharp)
    );
}

#[test]
fn letter_spacing_widens_a_line() {
    let Some(tight) = draw("Grace", plain()) else {
        return;
    };
    let spaced = draw(
        "Grace",
        SlideStyle {
            letter_spacing: 0.3,
            ..plain()
        },
    )
    .unwrap();
    let width = |image: &RgbaImage| {
        let (a, b) = lit_span(image, 0, image.height).unwrap();
        b - a
    };
    // Four gaps between five letters, each 0.3 of the font size wider.
    let expected = 4.0 * 0.3 * 0.12 * SIZE.1 as f32;
    let grown = (width(&spaced) - width(&tight)) as f32;
    assert!(
        (grown - expected).abs() <= 3.0,
        "spacing widens the word by {grown} pixels, expected about {expected}"
    );
}

#[test]
fn justified_lines_reach_both_edges_except_the_last() {
    let text = "Amazing grace how sweet the sound that saved a wretch like me";
    let start = SlideStyle {
        align: TextAlign::Start,
        ..plain()
    };
    let Some(left) = draw(text, start.clone()) else {
        return;
    };
    let justified = draw(
        text,
        SlideStyle {
            align: TextAlign::Justify,
            ..start
        },
    )
    .unwrap();

    // The first line: same left edge, but justified reaches further right.
    let (top, bottom) = lit_rows(&left).unwrap();
    let line = (SIZE.1 as f32 * 0.12) as u32;
    assert!(bottom - top > line * 2, "the text wraps onto several lines");
    let first = top + line / 2;
    let (left_start, left_end) = lit_span(&left, top, first).unwrap();
    let (just_start, just_end) = lit_span(&justified, top, first).unwrap();
    assert!(
        left_start.abs_diff(just_start) <= 2,
        "both start at the left"
    );
    assert!(
        just_end > left_end + 4,
        "the justified first line is wider ({just_end} against {left_end})"
    );
    let box_right = (SIZE.0 as f32 * (0.5 + 0.88 / 2.0)) as u32;
    assert!(
        just_end + 6 >= box_right,
        "it reaches the box's right edge ({just_end}, box ends at {box_right})"
    );

    // The last line stays as it is.
    let last = bottom.saturating_sub(line / 3);
    assert_eq!(
        lit_span(&left, last, bottom + 1),
        lit_span(&justified, last, bottom + 1),
        "the last line is not stretched"
    );
}
