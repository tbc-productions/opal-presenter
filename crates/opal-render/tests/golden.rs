//! Golden images: the example songs drawn on a real GPU and compared with
//! the PNGs in `tests/golden/`.
//!
//! Every slide here uses only the bundled test font (Tuffy, public domain),
//! so the pictures do not depend on the fonts a machine has. GPUs still
//! anti-alias slightly differently, so a comparison allows small
//! differences: a pixel counts as different only past [`PIXEL_TOLERANCE`],
//! and a few such pixels ([`DIFFERENT_PER_THOUSAND`]) are allowed.
//!
//! Machines without a GPU adapter (some CI runners) skip these tests with a
//! message. To accept new pictures after an intended change, run
//!
//! ```text
//! OPAL_UPDATE_GOLDENS=1 cargo test -p opal-render --test integration golden::
//! ```
//!
//! and look at every changed PNG before committing it. A failing comparison
//! writes what it drew next to the test's temporary files and says where.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use opal_model::style::NoStyles;
use opal_model::{Item, LanguageChoice, LanguageTag, VariationId};
use opal_render::{
    ChordDisplay, GpuError, HeadlessError, HeadlessRenderer, ItemStyles, RgbaImage, Slide,
    SlideLook, SlideStyle,
};

/// How far apart two channels may be before a pixel counts as different.
const PIXEL_TOLERANCE: u8 = 48;

/// How many pixels in a thousand may differ.
const DIFFERENT_PER_THOUSAND: usize = 2;

/// Small pictures keep the repository small; the shapes are what matter.
const ASPECTS: [(&str, u32, u32); 3] = [("16x9", 384, 216), ("4x3", 288, 216), ("32x9", 768, 216)];

const TUFFY: &[u8] = include_bytes!("fonts/Tuffy.ttf");

fn renderer() -> Option<&'static Mutex<HeadlessRenderer>> {
    static RENDERER: OnceLock<Option<Mutex<HeadlessRenderer>>> = OnceLock::new();
    RENDERER
        .get_or_init(|| match HeadlessRenderer::new() {
            Ok(mut renderer) => {
                eprintln!("golden tests running on {}", renderer.gpu().describe());
                assert_eq!(renderer.register_font(TUFFY.to_vec()), ["Tuffy"]);
                Some(Mutex::new(renderer))
            }
            Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
                eprintln!("SKIPPED: golden tests need a GPU adapter and none was found ({why})");
                None
            }
            Err(error) => panic!("GPU set-up failed: {error}"),
        })
        .as_ref()
}

fn example(name: &str) -> Item {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schemas/examples")
        .join(name);
    Item::from_slice(&std::fs::read(path).unwrap())
        .unwrap()
        .item
}

/// The default look, in the test font only. Tuffy has a single weight-500
/// face, so a black placeholder weight gives it the faux-bold look the
/// default style has with system fonts.
fn look(chords: ChordDisplay) -> SlideLook {
    SlideLook {
        style: SlideStyle {
            font_family: "Tuffy".into(),
            font_weight: 900,
            ..SlideStyle::default()
        },
        chords,
        ..SlideLook::default()
    }
}

/// Slide `index` of `item` in `variation` and `languages`, with the item's
/// fallback styles.
fn slide(
    item: &Item,
    variation: Option<&str>,
    languages: Option<(&str, &str)>,
    index: usize,
    chords: ChordDisplay,
) -> Slide {
    let variation = variation.map(VariationId::from);
    let languages =
        languages.map(|(a, b)| LanguageChoice::two(LanguageTag::from(a), LanguageTag::from(b)));
    let resolved = item
        .resolve(variation.as_ref(), languages.as_ref())
        .unwrap();
    let styles = ItemStyles::for_item(item);
    Slide::from_resolved(
        &resolved.slides[index],
        &styles.sources(&NoStyles),
        &look(chords),
    )
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn decode(path: &Path) -> Option<RgbaImage> {
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    (info.color_type == png::ColorType::Rgba).then_some(RgbaImage {
        width: info.width,
        height: info.height,
        pixels,
    })
}

/// How many pixels differ by more than the tolerance.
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

/// Draws `slide` at every aspect ratio and compares each with its golden.
fn check(name: &str, slide: &Slide) {
    let Some(renderer) = renderer() else {
        return;
    };
    let mut renderer = renderer
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let update = std::env::var_os("OPAL_UPDATE_GOLDENS").is_some();
    let mut failures = Vec::new();
    for (aspect, width, height) in ASPECTS {
        let image = renderer.render_slide(slide, width, height).unwrap();
        let file = format!("{name}-{aspect}.png");
        let path = golden_dir().join(&file);
        if update {
            std::fs::create_dir_all(golden_dir()).unwrap();
            std::fs::write(&path, image.to_png().unwrap()).unwrap();
            eprintln!("updated {}", path.display());
            continue;
        }
        let Some(golden) = decode(&path) else {
            failures.push(format!(
                "{file}: no golden image; run with OPAL_UPDATE_GOLDENS=1 to create it"
            ));
            continue;
        };
        if (golden.width, golden.height) != (image.width, image.height) {
            failures.push(format!(
                "{file}: golden is {}×{}",
                golden.width, golden.height
            ));
            continue;
        }
        let different = differing(&golden, &image);
        let allowed = (width * height) as usize * DIFFERENT_PER_THOUSAND / 1000;
        eprintln!("{file}: {different} pixels differ (at most {allowed} may)");
        if different > allowed {
            let actual = Path::new(env!("CARGO_TARGET_TMPDIR")).join(&file);
            std::fs::write(&actual, image.to_png().unwrap()).unwrap();
            failures.push(format!(
                "{file}: {different} pixels differ (at most {allowed} may); drew {}",
                actual.display()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Plain lines with hidden chords, and runs using a style (Emphasis: gold
/// italic) from the item's fallbacks.
#[test]
fn be_thou_my_vision_with_a_style() {
    let song = example("be-thou-my-vision.opal");
    check(
        "be-thou-my-vision-1",
        &slide(&song, None, None, 0, ChordDisplay::Hidden),
    );
}

/// A bold, highlighted, smaller style and a superscript run.
#[test]
fn be_thou_my_vision_reference() {
    let song = example("be-thou-my-vision.opal");
    check(
        "be-thou-my-vision-ref",
        &slide(&song, None, None, 3, ChordDisplay::Hidden),
    );
}

/// A run's own italic beside a styled run.
#[test]
fn amazing_grace_with_marks() {
    let song = example("amazing-grace.opal");
    check(
        "amazing-grace-2",
        &slide(&song, None, None, 1, ChordDisplay::Hidden),
    );
}

/// Two languages, transposed for the youth variation, with chords shown
/// above both.
#[test]
fn amazing_grace_in_two_languages_with_chords() {
    let song = example("amazing-grace.opal");
    check(
        "amazing-grace-youth-es-chords",
        &slide(
            &song,
            Some("youth"),
            Some(("en", "es")),
            0,
            ChordDisplay::Above,
        ),
    );
}
