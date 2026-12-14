//! Alerts drawn on a real GPU: the band where the style puts it, in its
//! colour, and scrolling words moving across it frame by frame.
//!
//! Without a GPU adapter these tests say why and pass.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use opal_model::theme::SafeArea;
use opal_render::{
    AlertLook, AlertPlace, AlertScroll, GpuError, HeadlessError, HeadlessRenderer, Picture,
    RgbaImage, alert_overlay,
};

fn renderer() -> Option<&'static Mutex<HeadlessRenderer>> {
    static RENDERER: OnceLock<Option<Mutex<HeadlessRenderer>>> = OnceLock::new();
    RENDERER
        .get_or_init(|| match HeadlessRenderer::new() {
            Ok(renderer) => Some(Mutex::new(renderer)),
            Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
                eprintln!("SKIPPED: GPU tests need a GPU adapter and none was found ({why})");
                None
            }
            Err(error) => panic!("GPU set-up failed: {error}"),
        })
        .as_ref()
}

macro_rules! renderer_or_skip {
    () => {
        match renderer() {
            Some(renderer) => renderer.lock().unwrap_or_else(|e| e.into_inner()),
            None => return,
        }
    };
}

const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;

fn render(
    renderer: &mut HeadlessRenderer,
    look: &AlertLook,
    scroll: Option<AlertScroll>,
    age: Duration,
) -> RgbaImage {
    let overlay = alert_overlay(
        "Parents of 42 to the nursery",
        look,
        scroll,
        SafeArea::NONE,
        1,
    );
    let picture = Picture {
        overlay: Some(Arc::new(overlay)),
        overlay_mix: 1.0,
        overlay_age: age,
        ..Picture::still(None)
    };
    renderer.render(&picture, None, WIDTH, HEIGHT).unwrap()
}

fn red_band() -> AlertLook {
    AlertLook {
        band: "#C00000".into(),
        band_opacity: 1.0,
        text: "#FFFFFF".into(),
        ..AlertLook::default()
    }
}

fn is_band(pixel: [u8; 4]) -> bool {
    pixel[0] > 150 && pixel[1] < 40 && pixel[2] < 40
}

fn is_white(pixel: [u8; 4]) -> bool {
    pixel[..3].iter().all(|&c| c > 200)
}

/// The rows where the band shows at the left edge (no words there).
fn band_rows(image: &RgbaImage) -> Vec<u32> {
    (0..image.height)
        .filter(|&y| is_band(image.pixel(2, y)))
        .collect()
}

/// White pixels in each column, left to right.
fn white_columns(image: &RgbaImage) -> Vec<usize> {
    (0..image.width)
        .map(|x| {
            (0..image.height)
                .filter(|&y| is_white(image.pixel(x, y)))
                .count()
        })
        .collect()
}

#[test]
fn the_band_goes_where_the_style_says() {
    let mut renderer = renderer_or_skip!();
    for (place, expect_top) in [
        (AlertPlace::Top, true),
        (AlertPlace::Bottom, false),
        (AlertPlace::Middle, false),
    ] {
        let look = AlertLook {
            place,
            ..red_band()
        };
        let image = render(&mut renderer, &look, None, Duration::ZERO);
        let rows = band_rows(&image);
        assert!(!rows.is_empty(), "{place:?}: no band");
        let (first, last) = (rows[0], *rows.last().unwrap());
        // A little over twice the words' height: 13% of 360.
        let tall = last - first + 1;
        assert!((44..=51).contains(&tall), "{place:?}: band {tall} px tall");
        match place {
            AlertPlace::Top => assert!(first <= 1 && expect_top),
            AlertPlace::Bottom => assert!(last >= HEIGHT - 2),
            AlertPlace::Middle => {
                let middle = u32::midpoint(first, last);
                assert!((HEIGHT / 2 - 3..=HEIGHT / 2 + 3).contains(&middle));
            }
        }
        // The words stand in the band, in white.
        let words: usize = white_columns(&image).iter().sum();
        assert!(words > 200, "{place:?}: only {words} white pixels");
    }
}

#[test]
fn a_see_through_band_lets_the_picture_show() {
    let mut renderer = renderer_or_skip!();
    let red = |band_opacity: f32, renderer: &mut HeadlessRenderer| {
        let look = AlertLook {
            band_opacity,
            ..red_band()
        };
        render(renderer, &look, None, Duration::ZERO).pixel(2, HEIGHT - 4)[0]
    };
    let solid = red(1.0, &mut renderer);
    let half = red(0.5, &mut renderer);
    let none = red(0.0, &mut renderer);
    assert!(solid > 180, "solid band: red {solid}");
    assert!(half > 40 && half + 30 < solid, "half band: red {half}");
    assert!(none < 10, "no band: red {none}");
}

#[test]
fn scrolling_words_cross_the_band() {
    let mut renderer = renderer_or_skip!();
    let scroll = AlertScroll {
        pass: Duration::from_secs(10),
        passes: 1,
    };
    let look = red_band();
    let first_white = |image: &RgbaImage| white_columns(image).iter().position(|&n| n > 0);
    // At the start the words are just off the right edge: only the band.
    let start = render(&mut renderer, &look, Some(scroll), Duration::ZERO);
    assert_ne!(band_rows(&start), Vec::<u32>::new());
    assert_eq!(first_white(&start), None, "words showing before they enter");
    // A little later they have come in from the right.
    let early = render(&mut renderer, &look, Some(scroll), Duration::from_secs(2));
    let early_left = first_white(&early).expect("words have entered");
    assert!(early_left > WIDTH as usize / 2, "entered at {early_left}");
    // Later still they are further left.
    let later = render(&mut renderer, &look, Some(scroll), Duration::from_secs(4));
    let later_left = first_white(&later).expect("words still showing");
    assert!(
        later_left < early_left,
        "{later_left} is not left of {early_left}"
    );
    // Words never show outside the band.
    let rows = band_rows(&later);
    for y in (0..HEIGHT).filter(|y| !rows.contains(y)) {
        assert!(
            (0..WIDTH).all(|x| !is_white(later.pixel(x, y))),
            "white outside the band on row {y}"
        );
    }
    // Once they have crossed, only the band is left until the alert hides.
    let done = render(&mut renderer, &look, Some(scroll), Duration::from_secs(11));
    assert_eq!(first_white(&done), None);
}
