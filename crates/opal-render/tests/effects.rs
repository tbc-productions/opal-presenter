//! Transitions and filters on a real GPU: golden images sampled mid-way,
//! and properties of the pictures (directions, shared backgrounds, blur
//! that scales with the output).
//!
//! Golden images are small (160 × 90) and use only the test font, so they
//! match on any machine with a GPU, within a tolerance for anti-aliasing.
//! Machines without a GPU adapter skip these tests with a message. To
//! accept new pictures after an intended change, run
//!
//! ```text
//! OPAL_UPDATE_GOLDENS=1 cargo test -p opal-render --test integration effects::
//! ```
//!
//! and look at every changed PNG before committing it.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "pixel arithmetic on small test images"
)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use opal_render::{
    Background, Direction, Easing, Filter, FilterChain, GpuError, HeadlessError, HeadlessRenderer,
    Picture, Pipeline, Rgba, RgbaImage, Slide, SlideCache, SlideRenderer, SlideStyle, TestPattern,
    Transition, TransitionKind, VideoFrames,
};

const TUFFY: &[u8] = include_bytes!("fonts/Tuffy.ttf");

const SIZE: (u32, u32) = (160, 90);

/// How far apart two channels may be before a pixel counts as different.
const PIXEL_TOLERANCE: u8 = 40;

/// How many pixels in a thousand may differ.
const DIFFERENT_PER_THOUSAND: usize = 4;

const RED: Rgba = Rgba([170, 40, 40, 255]);
const BLUE: Rgba = Rgba([40, 60, 170, 255]);

fn renderer() -> Option<&'static Mutex<HeadlessRenderer>> {
    static RENDERER: OnceLock<Option<Mutex<HeadlessRenderer>>> = OnceLock::new();
    RENDERER
        .get_or_init(|| match HeadlessRenderer::new() {
            Ok(mut renderer) => {
                eprintln!("effects tests running on {}", renderer.gpu().describe());
                assert_eq!(renderer.register_font(TUFFY.to_vec()), ["Tuffy"]);
                Some(Mutex::new(renderer))
            }
            Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
                eprintln!("SKIPPED: effects tests need a GPU adapter and none was found ({why})");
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

fn slide(text: &str) -> Arc<Slide> {
    Arc::new(Slide {
        style: SlideStyle {
            font_family: "Tuffy".into(),
            font_weight: 900,
            font_size: 0.4,
            ..SlideStyle::default()
        },
        ..Slide::from_text(text)
    })
}

/// "A" on red going to "B" on blue (a new item: the backgrounds differ),
/// `progress` of the way through with linear easing.
fn item_change(kind: TransitionKind, progress: f32) -> Picture {
    Picture {
        from: Some(slide("A")),
        from_background: Some(Background::Colour(RED)),
        to_background: Some(Background::Colour(BLUE)),
        mix: progress,
        transition: Transition {
            easing: Easing::Linear,
            ..Transition::new(kind, Duration::from_millis(500))
        },
        ..Picture::still(Some(slide("B")))
    }
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/effects")
}

fn decode(path: &Path) -> Option<RgbaImage> {
    RgbaImage::from_png(&std::fs::read(path).ok()?).ok()
}

fn differing(a: &RgbaImage, b: &RgbaImage) -> usize {
    a.pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.pixels.as_chunks::<4>().0)
        .filter(|(p, q)| {
            p.iter()
                .zip(q.iter())
                .any(|(x, y)| x.abs_diff(*y) > PIXEL_TOLERANCE)
        })
        .count()
}

/// Compares `image` with the golden `name`, or writes it when updating.
fn check(name: &str, image: &RgbaImage) -> Result<(), String> {
    let path = golden_dir().join(format!("{name}.png"));
    if std::env::var_os("OPAL_UPDATE_GOLDENS").is_some() {
        std::fs::create_dir_all(golden_dir()).unwrap();
        std::fs::write(&path, image.to_png().unwrap()).unwrap();
        eprintln!("updated {}", path.display());
        return Ok(());
    }
    let Some(golden) = decode(&path) else {
        return Err(format!(
            "{name}: no golden image; run with OPAL_UPDATE_GOLDENS=1 to create it"
        ));
    };
    let different = differing(&golden, image);
    let allowed = (image.width * image.height) as usize * DIFFERENT_PER_THOUSAND / 1000;
    if different > allowed {
        let actual = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.png"));
        std::fs::write(&actual, image.to_png().unwrap()).unwrap();
        return Err(format!(
            "{name}: {different} pixels differ (at most {allowed} may); drew {}",
            actual.display()
        ));
    }
    Ok(())
}

fn close(a: [u8; 4], b: Rgba, tolerance: u8) -> bool {
    a[..3]
        .iter()
        .zip(&b.0[..3])
        .all(|(x, y)| x.abs_diff(*y) <= tolerance)
}

#[test]
fn transitions_mid_way_match_their_goldens() {
    let mut renderer = renderer_or_skip!();
    let mut failures = Vec::new();
    for kind in TransitionKind::ALL {
        if kind == TransitionKind::Cut {
            continue;
        }
        let image = renderer
            .render(&item_change(kind, 0.5), None, SIZE.0, SIZE.1)
            .unwrap();
        if let Err(failure) = check(&format!("transition-{}", kind.name()), &image) {
            failures.push(failure);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_transition_starts_on_the_old_picture_and_ends_on_the_new() {
    let mut renderer = renderer_or_skip!();
    let corner = (2, 2);
    for kind in TransitionKind::ALL {
        let start = renderer
            .render(&item_change(kind, 0.0), None, SIZE.0, SIZE.1)
            .unwrap();
        let end = renderer
            .render(&item_change(kind, 1.0), None, SIZE.0, SIZE.1)
            .unwrap();
        assert!(
            close(start.pixel(corner.0, corner.1), RED, 2),
            "{kind:?} starts on red: {:?}",
            start.pixel(corner.0, corner.1)
        );
        assert!(
            close(end.pixel(corner.0, corner.1), BLUE, 2),
            "{kind:?} ends on blue: {:?}",
            end.pixel(corner.0, corner.1)
        );
    }
}

/// Through black, wipes and zooms: half-way, each is neither the old
/// picture nor the new one.
#[test]
fn restored_transitions_are_between_their_ends_half_way() {
    let mut renderer = renderer_or_skip!();
    let (w, h) = SIZE;
    let start = renderer
        .render(&item_change(TransitionKind::Cut, 0.0), None, w, h)
        .unwrap();
    let end = renderer
        .render(&item_change(TransitionKind::Cut, 1.0), None, w, h)
        .unwrap();
    for kind in [
        TransitionKind::ThroughBlack,
        TransitionKind::Wipe(Direction::Left),
        TransitionKind::Wipe(Direction::Right),
        TransitionKind::Wipe(Direction::Up),
        TransitionKind::Wipe(Direction::Down),
        TransitionKind::ZoomIn,
        TransitionKind::ZoomOut,
    ] {
        let middle = renderer
            .render(&item_change(kind, 0.5), None, w, h)
            .unwrap();
        let least = (w * h) as usize / 20;
        assert!(
            differing(&middle, &start) > least,
            "{kind:?} half-way is still the old picture"
        );
        assert!(
            differing(&middle, &end) > least,
            "{kind:?} half-way is already the new picture"
        );
    }
    // Through black is black half-way.
    let black = renderer
        .render(&item_change(TransitionKind::ThroughBlack, 0.5), None, w, h)
        .unwrap();
    assert!(close(black.pixel(2, 2), Rgba([0, 0, 0, 255]), 2));
    // A wipe to the left uncovers the new picture from the right.
    let wipe = renderer
        .render(
            &item_change(TransitionKind::Wipe(Direction::Left), 0.25),
            None,
            w,
            h,
        )
        .unwrap();
    assert!(close(wipe.pixel(w - 3, h / 2), BLUE, 2));
    assert!(close(wipe.pixel(2, h / 2), RED, 2));
}

/// A quarter of the way through, the new picture has come in from the side
/// opposite its direction.
#[test]
fn slides_come_from_the_right_side() {
    let mut renderer = renderer_or_skip!();
    let (w, h) = SIZE;
    // A point near the edge the new picture enters from, and one far from it.
    let edges = [
        (Direction::Left, (w - 3, h / 2), (2, h / 2)),
        (Direction::Right, (2, h / 2), (w - 3, h / 2)),
        (Direction::Up, (w / 2, h - 3), (w / 2, 2)),
        (Direction::Down, (w / 2, 2), (w / 2, h - 3)),
    ];
    for (direction, entering, far) in edges {
        {
            let kind = TransitionKind::Slide(direction);
            let image = renderer
                .render(&item_change(kind, 0.25), None, w, h)
                .unwrap();
            let (a, b) = (
                image.pixel(entering.0, entering.1),
                image.pixel(far.0, far.1),
            );
            assert!(
                close(a, BLUE, 8),
                "{kind:?}: new picture at {entering:?}: {a:?}"
            );
            assert!(close(b, RED, 8), "{kind:?}: old picture at {far:?}: {b:?}");
        }
    }
}

/// A slide moves the old picture out as the new one comes in: half-way,
/// the left half is the old picture moved over and the right half the new
/// one, with no pixel showing both (no overlapping words).
#[test]
fn a_slide_moves_the_old_picture_out_as_the_new_comes_in() {
    let mut renderer = renderer_or_skip!();
    let (w, h) = SIZE;
    let image = renderer
        .render(
            &item_change(TransitionKind::Slide(Direction::Left), 0.5),
            None,
            w,
            h,
        )
        .unwrap();
    // Between two slides of one item the background is shared and only
    // the words move: half-way, the old words have moved half a screen
    // left and the new ones are half a screen from their place, so each
    // half of the picture is one slide's words, moved, and nothing else.
    let shared = Some(Background::Colour(RED));
    let words = |text: &str| Picture {
        to_background: shared.clone(),
        from_background: shared.clone(),
        ..Picture::still(Some(slide(text)))
    };
    let old_words = renderer.render(&words("A"), None, w, h).unwrap();
    let new_words = renderer.render(&words("B"), None, w, h).unwrap();
    let moving = renderer
        .render(
            &Picture {
                from: Some(slide("A")),
                mix: 0.5,
                transition: Transition {
                    easing: Easing::Linear,
                    ..Transition::new(
                        TransitionKind::Slide(Direction::Left),
                        Duration::from_millis(500),
                    )
                },
                ..words("B")
            },
            None,
            w,
            h,
        )
        .unwrap();
    let mut wrong = 0;
    for y in 0..h {
        for x in 0..w {
            if x.abs_diff(w / 2) <= 1 {
                continue;
            }
            let expected = if x < w / 2 {
                old_words.pixel(x + w / 2, y)
            } else {
                new_words.pixel(x - w / 2, y)
            };
            let got = moving.pixel(x, y);
            if got
                .iter()
                .zip(&expected)
                .any(|(p, q)| p.abs_diff(*q) > PIXEL_TOLERANCE)
            {
                wrong += 1;
            }
        }
    }
    assert!(
        wrong <= (w * h) as usize * DIFFERENT_PER_THOUSAND / 1000,
        "{wrong} pixels are not one slide's words, moved"
    );
    for y in (0..h).step_by(7) {
        for x in (0..w).step_by(7) {
            // Leave the one-pixel seam where the two meet.
            if x.abs_diff(w / 2) <= 1 {
                continue;
            }
            let [red, green, blue, _] = image.pixel(x, y).map(i32::from);
            let p = image.pixel(x, y);
            // Each pixel is its own side's picture (its background, white
            // letter and the letter's soft edge), never a mix of the two: any
            // of the old red in the new blue half, or blue in the red half,
            // lifts that channel above green.
            let own = if x < w / 2 {
                blue <= green + 12
            } else {
                red <= green + 12
            };
            assert!(
                own,
                "({x}, {y}) is {p:?}, not only the {} picture",
                if x < w / 2 { "old" } else { "new" }
            );
        }
    }
}

/// Blur in, Drop in and Fade and scale fade the new picture in over the
/// old one, each with its own movement; part-way, the new picture is
/// softened, higher than its place or smaller than full size.
#[test]
fn the_fades_with_movement_move_the_new_picture() {
    let mut renderer = renderer_or_skip!();
    // Big enough for the blur to show.
    let (w, h) = (640, 360);
    let fade = renderer
        .render(&item_change(TransitionKind::Fade, 0.3), None, w, h)
        .unwrap();
    for kind in [
        TransitionKind::BlurIn,
        TransitionKind::DropIn,
        TransitionKind::FadeAndScale,
        TransitionKind::Rise,
        TransitionKind::Reveal(opal_render::Direction::Left),
    ] {
        let image = renderer
            .render(&item_change(kind, 0.3), None, w, h)
            .unwrap();
        // The backgrounds mix as in a fade, edges included (the moved
        // picture's edges stretch to fill them).
        for (x, y) in [(2, h / 2), (w - 3, h / 2)] {
            assert!(
                close(image.pixel(x, y), Rgba(fade.pixel(x, y)), 6),
                "{kind:?}: background at ({x}, {y}) {:?} against a fade's {:?}",
                image.pixel(x, y),
                fade.pixel(x, y)
            );
        }
        let changed = image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(fade.pixels.as_chunks::<4>().0)
            .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 6))
            .count();
        assert!(
            changed > (w * h) as usize / 200,
            "{kind:?} looks the same as a fade ({changed} pixels differ)"
        );
        // Finished, each is exactly the new picture.
        let end = renderer
            .render(&item_change(kind, 1.0), None, w, h)
            .unwrap();
        let plain = renderer
            .render(&item_change(TransitionKind::Cut, 1.0), None, w, h)
            .unwrap();
        assert_eq!(
            differing(&end, &plain),
            0,
            "{kind:?} ends exactly on the new picture"
        );
    }
}

/// The height of the middle of what is bright in `image`, weighted by
/// brightness: where its words are.
fn middle_of_words(image: &RgbaImage) -> f32 {
    let (mut sum, mut weight) = (0.0, 0.0);
    for y in 0..image.height {
        for x in 0..image.width {
            let [r, g, b, _] = image.pixel(x, y);
            let light = f32::from(r) + f32::from(g) + f32::from(b);
            sum += light * y as f32;
            weight += light;
        }
    }
    sum / weight.max(1.0)
}

/// A rise takes the old words up out of their place and brings the new ones
/// up into theirs.
#[test]
fn a_rise_moves_both_pictures_up() {
    let mut renderer = renderer_or_skip!();
    let (w, h) = (320, 180);
    let black = Some(Background::Colour(Rgba([0, 0, 0, 255])));
    let mut at = |from: Option<Arc<Slide>>, to: Option<Arc<Slide>>, mix: f32| {
        let picture = Picture {
            from,
            to,
            from_background: black.clone(),
            to_background: black.clone(),
            mix,
            transition: Transition {
                easing: Easing::Linear,
                ..Transition::new(TransitionKind::Rise, Duration::from_millis(500))
            },
            ..Picture::still(None)
        };
        middle_of_words(&renderer.render(&picture, None, w, h).unwrap())
    };
    let leaving_still = at(Some(slide("A")), None, 0.0);
    let leaving = at(Some(slide("A")), None, 0.5);
    let coming = at(None, Some(slide("B")), 0.5);
    let coming_still = at(None, Some(slide("B")), 1.0);
    assert!(
        leaving < leaving_still - 2.0,
        "the old words rise: {leaving} from {leaving_still}"
    );
    assert!(
        coming > coming_still + 2.0,
        "the new words come from below: {coming} to {coming_still}"
    );
}

/// A film dissolve mixes light, not sRGB values: half-way between red and
/// blue it is brighter than a fade, which dims through the middle.
#[test]
fn a_film_dissolve_keeps_its_light_half_way() {
    let mut renderer = renderer_or_skip!();
    let (w, h) = SIZE;
    let fade = renderer
        .render(&item_change(TransitionKind::Fade, 0.5), None, w, h)
        .unwrap();
    let film = renderer
        .render(&item_change(TransitionKind::FilmDissolve, 0.5), None, w, h)
        .unwrap();
    // Red (170, 40, 40) and blue (40, 60, 170) mixed in linear light and
    // back: about (127, 51, 127); a fade gives (105, 50, 105).
    assert!(
        close(film.pixel(2, 2), Rgba([127, 51, 127, 255]), 3),
        "{:?}",
        film.pixel(2, 2)
    );
    assert!(close(fade.pixel(2, 2), Rgba([105, 50, 105, 255]), 3));
    // Its ends are exactly the old and new pictures, through the round
    // trip to linear light and back.
    for mix in [0.0, 1.0] {
        let film = renderer
            .render(&item_change(TransitionKind::FilmDissolve, mix), None, w, h)
            .unwrap();
        let cut = renderer
            .render(&item_change(TransitionKind::Cut, mix), None, w, h)
            .unwrap();
        assert_eq!(differing(&film, &cut), 0, "a film dissolve at {mix}");
    }
}

/// When only the slide changes, the background stays exactly as it is:
/// a push moves the text, never the video behind it.
#[test]
fn a_shared_background_stays_still() {
    let mut renderer = renderer_or_skip!();
    let video = Arc::new(VideoFrames::new(renderer.gpu()));
    let mut pattern = TestPattern::new(320, 180);
    video.upload(&pattern.frame(2.0));
    let background = Some(Background::Video(video.clone(), FilterChain::none()));
    let still = Picture {
        to_background: background.clone(),
        from_background: background.clone(),
        ..Picture::still(None)
    };
    let plain = renderer.render(&still, None, SIZE.0, SIZE.1).unwrap();
    // Through black takes the whole screen through black, video and all,
    // and a flash takes it through white.
    for kind in TransitionKind::ALL
        .into_iter()
        .filter(|kind| !matches!(kind, TransitionKind::ThroughBlack | TransitionKind::Flash))
    {
        let picture = Picture {
            from: Some(slide("A")),
            to: Some(slide("B")),
            from_background: background.clone(),
            to_background: background.clone(),
            mix: 0.4,
            transition: Transition::new(kind, Duration::from_millis(500)),
            ..Picture::still(None)
        };
        let image = renderer.render(&picture, None, SIZE.0, SIZE.1).unwrap();
        // The corners have no text: they show the video, untouched.
        for (x, y) in [
            (1, 1),
            (SIZE.0 - 2, 1),
            (1, SIZE.1 - 2),
            (SIZE.0 - 2, SIZE.1 - 2),
        ] {
            assert_eq!(
                image.pixel(x, y),
                plain.pixel(x, y),
                "{kind:?}: the video moved at ({x}, {y})"
            );
        }
    }
}

/// A test card: a gradient, colour bars and a white disc, so each filter's
/// effect is easy to see.
fn test_card((width, height): (u32, u32)) -> RgbaImage {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    let bars: [[u8; 3]; 6] = [
        [230, 50, 50],
        [240, 200, 40],
        [60, 190, 70],
        [40, 180, 220],
        [60, 70, 220],
        [200, 60, 200],
    ];
    for row in 0..height {
        for col in 0..width {
            let (across, down) = (col as f32 / width as f32, row as f32 / height as f32);
            let mut rgb = if down < 0.5 {
                bars[((across * 6.0) as usize).min(5)]
            } else {
                let g = (across * 255.0) as u8;
                [g, g, g]
            };
            let (dx, dy) = ((across - 0.7) * width as f32 / height as f32, down - 0.7);
            if (dx * dx + dy * dy).sqrt() < 0.15 {
                rgb = [255, 255, 255];
            }
            pixels.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    RgbaImage {
        width,
        height,
        pixels,
    }
}

fn filtered(renderer: &mut HeadlessRenderer, chain: &FilterChain, size: (u32, u32)) -> RgbaImage {
    let layer = renderer.layer_from_image(&test_card(size));
    let layer = Arc::new(renderer.filter(&layer, chain));
    let background = Some(Background::Image(layer));
    let picture = Picture {
        from_background: background.clone(),
        to_background: background,
        ..Picture::still(None)
    };
    renderer.render(&picture, None, size.0, size.1).unwrap()
}

#[test]
fn filters_match_their_goldens() {
    let mut renderer = renderer_or_skip!();
    let chains: [(&str, Vec<Filter>); 9] = [
        ("none", vec![]),
        ("blur", vec![Filter::Blur { radius: 0.02 }]),
        ("brightness", vec![Filter::Brightness(0.6)]),
        ("contrast", vec![Filter::Contrast(1.6)]),
        ("saturation", vec![Filter::Saturation(0.3)]),
        (
            "tint",
            vec![Filter::Tint {
                colour: Rgba([255, 170, 60, 255]),
                amount: 0.8,
            }],
        ),
        ("greyscale", vec![Filter::Greyscale(1.0)]),
        (
            "vignette",
            vec![Filter::Vignette {
                amount: 0.8,
                size: 0.3,
            }],
        ),
        (
            "chain",
            vec![
                Filter::Blur { radius: 0.01 },
                Filter::Greyscale(1.0),
                Filter::Brightness(0.8),
                Filter::Vignette {
                    amount: 0.6,
                    size: 0.4,
                },
            ],
        ),
    ];
    let mut failures = Vec::new();
    for (name, chain) in chains {
        let image = filtered(&mut renderer, &FilterChain(chain), SIZE);
        if let Err(failure) = check(&format!("filter-{name}"), &image) {
            failures.push(failure);
        }
    }
    // No filters leaves the card exactly as it was.
    let none = filtered(&mut renderer, &FilterChain::none(), SIZE);
    assert_eq!(none.pixels, test_card(SIZE).pixels);
    let grey = filtered(
        &mut renderer,
        &FilterChain(vec![Filter::Greyscale(1.0)]),
        SIZE,
    );
    assert!(
        grey.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1)
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A blur's radius is relative to the output height, so the same chain
/// looks the same at 720p and at 4K: the larger picture, scaled down,
/// matches the smaller.
#[test]
fn blur_scales_with_the_output() {
    let mut renderer = renderer_or_skip!();
    let chain = FilterChain(vec![Filter::Blur { radius: 0.03 }]);
    let small = filtered(&mut renderer, &chain, (320, 180));
    let large = filtered(&mut renderer, &chain, (1280, 720));
    let mut worst = 0_u8;
    for y in (8..172).step_by(4) {
        for x in (8..312).step_by(4) {
            // Average the 4 × 4 block of the large picture over this pixel.
            let mut sum = [0_u32; 3];
            for dy in 0..4 {
                for dx in 0..4 {
                    let p = large.pixel(x * 4 + dx, y * 4 + dy);
                    for c in 0..3 {
                        sum[c] += u32::from(p[c]);
                    }
                }
            }
            let p = small.pixel(x, y);
            for c in 0..3 {
                worst = worst.max(p[c].abs_diff((sum[c] / 16) as u8));
            }
        }
    }
    assert!(worst <= 12, "blur differs by up to {worst} between sizes");
}

/// A filtered slide is drawn and filtered once, then reused.
#[test]
fn filtered_layers_are_cached() {
    let renderer = renderer_or_skip!();
    let gpu = renderer.gpu().clone();
    drop(renderer);
    let mut slides = SlideRenderer::new(&gpu, Pipeline::Gpu).unwrap();
    slides.register_font(TUFFY.to_vec());
    let cache = SlideCache::new(slides, 64 << 20);
    let chain = FilterChain(vec![Filter::Blur { radius: 0.01 }]);
    let a = slide("A");
    let first = cache.get_filtered(&a, 320, 180, &chain).unwrap().unwrap();
    let again = cache.get_filtered(&a, 320, 180, &chain).unwrap().unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    let unfiltered = cache.get(&a, 320, 180).unwrap().unwrap();
    assert!(!Arc::ptr_eq(&first, &unfiltered));
    assert_eq!(cache.len(), 2);
}

/// The cache of drawn slides keeps within its budget of bytes, dropping the
/// least recently used, but always keeps enough for a transition.
#[test]
fn slide_cache_stays_within_its_budget() {
    let renderer = renderer_or_skip!();
    let gpu = renderer.gpu().clone();
    drop(renderer);
    let mut slides = SlideRenderer::new(&gpu, Pipeline::Gpu).unwrap();
    slides.register_font(TUFFY.to_vec());
    // Room for ten 320 × 180 slides.
    let one = 320 * 180 * 4;
    let cache = SlideCache::new(slides, 10 * one);
    let first = slide("0");
    cache.get(&first, 320, 180).unwrap();
    for n in 1..40 {
        cache.get(&slide(&n.to_string()), 320, 180).unwrap();
        // Keep the first in use, so it is never the least recently used.
        cache.get(&first, 320, 180).unwrap();
        assert!(cache.bytes() <= 10 * one, "{} bytes held", cache.bytes());
    }
    assert_eq!(cache.len(), 10);
    let again = cache.get(&first, 320, 180).unwrap();
    assert!(again.is_some());
    assert_eq!(cache.len(), 10, "the slide in use was kept");

    // However large the slides, a transition's worth stays.
    let mut slides = SlideRenderer::new(&gpu, Pipeline::Gpu).unwrap();
    slides.register_font(TUFFY.to_vec());
    let tiny = SlideCache::new(slides, 1);
    for n in 0..10 {
        tiny.get(&slide(&n.to_string()), 64, 36).unwrap();
    }
    assert_eq!(tiny.len(), 6);
}
