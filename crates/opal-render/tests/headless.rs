//! Headless renders on a real GPU.
//!
//! CI runners without a GPU have no adapter. These tests then print why they
//! were skipped and pass, so the rest of the suite still runs there. No
//! golden images are compared: system fonts differ between platforms, so the
//! tests check properties of the picture instead.

use std::sync::{Arc, Mutex, OnceLock};

use opal_render::{
    GpuError, HeadlessError, HeadlessRenderer, Picture, RgbaImage, Slide, TestPattern, VideoFrames,
};

const LYRIC: &str = "Amazing grace, how sweet the sound\nThat saved a wretch like me\nI once was lost, but now am found\nWas blind, but now I see";

/// One renderer for all tests: setting up vello takes a moment.
fn renderer() -> Option<&'static Mutex<HeadlessRenderer>> {
    static RENDERER: OnceLock<Option<Mutex<HeadlessRenderer>>> = OnceLock::new();
    RENDERER
        .get_or_init(|| match HeadlessRenderer::new() {
            Ok(renderer) => {
                eprintln!("GPU tests running on {}", renderer.gpu().describe());
                Some(Mutex::new(renderer))
            }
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

fn is_lit(pixel: [u8; 4]) -> bool {
    pixel[..3].iter().any(|&c| c > 24)
}

/// The bounding box of lit pixels, and how many there are.
fn lit_box(image: &RgbaImage) -> Option<((u32, u32, u32, u32), usize)> {
    let mut found: Option<(u32, u32, u32, u32)> = None;
    let mut count = 0;
    for y in 0..image.height {
        for x in 0..image.width {
            if is_lit(image.pixel(x, y)) {
                count += 1;
                found = Some(match found {
                    None => (x, y, x, y),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                });
            }
        }
    }
    found.map(|b| (b, count))
}

#[test]
fn lyrics_fit_every_aspect_ratio() {
    let mut renderer = renderer_or_skip!();
    let slide = Slide::from_text(LYRIC);
    for (name, width, height) in [("16:9", 640, 360), ("4:3", 480, 360), ("32:9", 1280, 360)] {
        let image = renderer.render_slide(&slide, width, height).unwrap();
        assert_eq!((image.width, image.height), (width, height));
        assert!(
            image.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255),
            "{name}: output must be opaque"
        );
        let Some(((x0, y0, x1, y1), lit)) = lit_box(&image) else {
            panic!("{name}: nothing was drawn (are any fonts installed?)");
        };
        let area = (width * height) as usize;
        assert!(lit * 50 > area, "{name}: only {lit} of {area} pixels lit");
        // Text, outline and shadow stay clear of the edges...
        let (mx, my) = (width / 50, height / 50);
        assert!(
            x0 >= mx && x1 < width - mx,
            "{name}: x {x0}..{x1} of {width}"
        );
        assert!(
            y0 >= my && y1 < height - my,
            "{name}: y {y0}..{y1} of {height}"
        );
        // ...and the block is roughly centred (the shadow pulls it right and
        // down a little).
        let cx = f64::from(x0 + x1) / 2.0 - f64::from(width) / 2.0;
        let cy = f64::from(y0 + y1) / 2.0 - f64::from(height) / 2.0;
        assert!(
            cx.abs() < f64::from(width) * 0.03,
            "{name}: off centre by {cx}"
        );
        assert!(
            cy.abs() < f64::from(height) * 0.03,
            "{name}: off centre by {cy}"
        );
        // The white text fill is there, not just outline and shadow.
        let white = (y0..=y1)
            .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
            .filter(|&(x, y)| image.pixel(x, y)[..3].iter().all(|&c| c > 230))
            .count();
        assert!(
            white * 4 > lit,
            "{name}: too little white text fill ({white} of {lit})"
        );
    }
}

#[test]
fn blank_is_black_and_empty_slide_is_black() {
    let mut renderer = renderer_or_skip!();
    let picture = Picture {
        black: 1.0,
        ..Picture::still(Some(Arc::new(Slide::from_text(LYRIC))))
    };
    let image = renderer.render(&picture, None, 320, 180).unwrap();
    assert!(lit_box(&image).is_none(), "blanked output must be black");
    let image = renderer.render_slide(&Slide::default(), 320, 180).unwrap();
    assert!(lit_box(&image).is_none(), "an empty slide draws nothing");
}

#[test]
fn cross_fade_mixes_both_slides() {
    let mut renderer = renderer_or_skip!();
    let a = Arc::new(Slide::from_text("Holy, holy, holy"));
    let b = Arc::new(Slide::from_text("Lord God Almighty\nEarly in the morning"));
    let at = |renderer: &mut HeadlessRenderer, mix| {
        let picture = Picture {
            from: Some(a.clone()),
            mix,
            transition: opal_render::Transition::fade(std::time::Duration::from_millis(500)),
            ..Picture::still(Some(b.clone()))
        };
        renderer.render(&picture, None, 320, 180).unwrap()
    };
    let start = at(&mut renderer, 0.0);
    let middle = at(&mut renderer, 0.5);
    let end = at(&mut renderer, 1.0);
    assert_ne!(start.pixels, end.pixels);
    assert_ne!(middle.pixels, start.pixels);
    assert_ne!(middle.pixels, end.pixels);
    // Fully faded matches the plain render of the second slide.
    let plain = renderer.render_slide(&b, 320, 180).unwrap();
    assert_eq!(end.pixels, plain.pixels);
}

#[test]
fn video_fills_the_background() {
    let mut renderer = renderer_or_skip!();
    let video = VideoFrames::new(renderer.gpu());
    let mut pattern = TestPattern::new(320, 180);
    video.upload(&pattern.frame(1.0));
    let picture = Picture::still(None);
    // 32:9 crops the 16:9 video; every corner must still be covered.
    let image = renderer.render(&picture, Some(&video), 640, 180).unwrap();
    for (x, y) in [(0, 0), (639, 0), (0, 179), (639, 179)] {
        assert!(is_lit(image.pixel(x, y)), "corner ({x}, {y}) is black");
    }
}

/// Two videos in their own boxes both play, and a third over them.
#[test]
fn several_videos_play_each_in_its_box() {
    let mut renderer = renderer_or_skip!();
    let boxed = |x: f64, width: f64, colour: [u8; 4]| {
        let video = VideoFrames::new(renderer.gpu());
        video.set_placement(opal_model::media::VideoPlacement {
            within: Some(opal_model::media::PageBox {
                x,
                y: 0.25,
                width,
                height: 0.5,
                aspect: 16.0 / 9.0,
            }),
            ..opal_model::media::VideoPlacement::default()
        });
        let pixels = (0..64 * 36).flat_map(|_| colour).collect();
        video.upload_still(&RgbaImage {
            width: 64,
            height: 36,
            pixels,
        });
        video
    };
    let (red, blue, green) = (
        boxed(0.05, 0.4, [220, 30, 30, 255]),
        boxed(0.55, 0.4, [30, 30, 220, 255]),
        boxed(0.4, 0.2, [30, 200, 30, 255]),
    );
    let picture = Picture::still(Some(Arc::new(Slide::default())));
    let image = renderer
        .render_over(&picture, &[&red, &blue, &green], 320, 180)
        .unwrap();
    let most = |pixel: [u8; 4]| (0..3).max_by_key(|at| pixel[*at]).unwrap();
    assert_eq!(most(image.pixel(40, 90)), 0, "the first in its box");
    assert_eq!(most(image.pixel(280, 90)), 2, "the second in its box");
    // The last is over the others where they meet.
    assert_eq!(most(image.pixel(160, 90)), 1);
    assert_eq!(most(image.pixel(130, 90)), 1);
    // Around them there is nothing.
    assert!(!is_lit(image.pixel(160, 10)) && !is_lit(image.pixel(5, 90)));
    // One video alone is as it always was.
    let alone = renderer.render_over(&picture, &[&red], 320, 180).unwrap();
    let plain = renderer.render(&picture, Some(&red), 320, 180).unwrap();
    assert_eq!(alone.pixels, plain.pixels);
}

/// A video's still frame (a thumbnail's, a screenshot's) comes back in
/// its own colours: red on the left, blue on the right.
#[test]
fn a_still_frame_keeps_its_colours() {
    let mut renderer = renderer_or_skip!();
    let video = VideoFrames::new(renderer.gpu());
    let (width, height) = (64, 36);
    let pixels = (0..width * height)
        .flat_map(|i| {
            if i % width < width / 2 {
                [220, 30, 30, 255]
            } else {
                [30, 30, 220, 255]
            }
        })
        .collect();
    video.upload_still(&RgbaImage {
        width,
        height,
        pixels,
    });
    let image = renderer
        .render(&Picture::still(None), Some(&video), 320, 180)
        .unwrap();
    let close = |got: [u8; 4], want: [u8; 3]| {
        got.iter()
            .zip(want)
            .all(|(g, w)| (i16::from(*g) - i16::from(w)).abs() <= 12)
    };
    assert!(
        close(image.pixel(40, 90), [220, 30, 30]),
        "{:?}",
        image.pixel(40, 90)
    );
    assert!(
        close(image.pixel(280, 90), [30, 30, 220]),
        "{:?}",
        image.pixel(280, 90)
    );
}

#[test]
fn png_output_decodes() {
    let mut renderer = renderer_or_skip!();
    let png = renderer
        .render_slide_png(&Slide::from_text("Amen"), 200, 150)
        .unwrap();
    let image = RgbaImage::from_png(&png).unwrap();
    assert_eq!((image.width, image.height), (200, 150));
    assert!(lit_box(&image).is_some());
}

#[test]
fn impossible_sizes_are_refused() {
    let mut renderer = renderer_or_skip!();
    let slide = Slide::from_text("Amen");
    assert!(matches!(
        renderer.render_slide(&slide, 0, 100),
        Err(HeadlessError::Size { .. })
    ));
    assert!(matches!(
        renderer.render_slide(&slide, 1_000_000, 100),
        Err(HeadlessError::Size { .. })
    ));
}

/// A key output: white where the words are, black elsewhere, and grey only
/// at their soft edges.
#[test]
fn keys_are_white_where_the_picture_is() {
    let mut renderer = renderer_or_skip!();
    let slide = Arc::new(Slide::from_text(LYRIC));
    let picture = Picture::still(Some(slide));
    renderer.set_key(true);
    let key = renderer.render(&picture, None, 640, 360);
    renderer.set_key(false);
    let key = key.unwrap();
    let mut white = 0;
    for y in 0..key.height {
        for x in 0..key.width {
            let [r, g, b, a] = key.pixel(x, y);
            assert!(r == g && g == b, "a key is grey, not ({r}, {g}, {b})");
            assert_eq!(a, 255);
            if r > 230 {
                white += 1;
            }
        }
    }
    assert!(
        white > 1000,
        "the words are white in the key ({white} pixels)"
    );
    assert_eq!(
        key.pixel(0, 0),
        [0, 0, 0, 255],
        "no background: black corners"
    );
}

/// A slide that draws plain-coloured pictures side by side, one to a
/// column.
#[derive(Debug)]
struct Columns {
    key: u64,
    pictures: Vec<vello::peniko::ImageData>,
}

impl Columns {
    fn slide(key: u64, pictures: &[((u32, u32), [u8; 4])]) -> Slide {
        let pictures = pictures
            .iter()
            .map(|&((width, height), colour)| vello::peniko::ImageData {
                data: vello::peniko::Blob::new(Arc::new(
                    colour.repeat(width as usize * height as usize),
                )),
                format: vello::peniko::ImageFormat::Rgba8,
                alpha_type: vello::peniko::ImageAlphaType::Alpha,
                width,
                height,
            })
            .collect();
        Slide {
            drawn: Some(opal_render::DrawnSlide::new(Arc::new(Self {
                key,
                pictures,
            }))),
            ..Slide::default()
        }
    }
}

impl opal_render::Drawn for Columns {
    fn key(&self) -> u64 {
        self.key
    }

    #[allow(clippy::cast_precision_loss)]
    fn scene(
        &self,
        _text: &mut opal_render::text::TextLayout,
        width: u32,
        height: u32,
    ) -> vello::Scene {
        use vello::kurbo::Affine;

        let mut scene = vello::Scene::new();
        let column = f64::from(width) / self.pictures.len() as f64;
        for (at, picture) in self.pictures.iter().enumerate() {
            let place = Affine::translate((column * at as f64, 0.0))
                * Affine::scale_non_uniform(
                    column / f64::from(picture.width),
                    f64::from(height) / f64::from(picture.height),
                );
            scene.draw_image(&vello::peniko::ImageBrush::new(picture.clone()), place);
        }
        scene
    }
}

/// A slide's pictures are all drawn whatever was drawn before it: a wide
/// picture is not left out because another presentation's pictures have
/// left it no room.
#[test]
fn a_wide_picture_is_drawn_after_another_presentations_pictures() {
    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];

    let mut renderer = renderer_or_skip!();
    let first = Columns::slide(
        1,
        &[
            ((1799, 2048), RED),
            ((1784, 1462), RED),
            ((944, 1204), RED),
            ((1358, 2048), RED),
            ((1730, 2048), RED),
        ],
    );
    let second = Columns::slide(
        2,
        &[
            ((1760, 992), BLUE),
            ((1760, 992), BLUE),
            ((1760, 992), BLUE),
            ((1760, 992), BLUE),
            ((4096, 2304), GREEN),
        ],
    );
    renderer.render_slide(&first, 500, 100).unwrap();
    for _ in 0..2 {
        let image = renderer.render_slide(&second, 500, 100).unwrap();
        assert_eq!(image.pixel(50, 50), BLUE);
        assert_eq!(image.pixel(450, 50), GREEN, "the wide picture is drawn");
    }
    // And the first slide's again, after the second's.
    let image = renderer.render_slide(&first, 500, 100).unwrap();
    assert_eq!(image.pixel(450, 50), RED);
}
