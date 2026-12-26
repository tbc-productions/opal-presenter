//! Presentations Opal draws itself: the test files in
//! `tests/presentations/` (written by `make.py` there, one per feature)
//! drawn on a real GPU and compared with the pictures in
//! `tests/golden/presentations/`.
//!
//! The files use only fonts bundled with Opal, so the pictures don't
//! depend on a machine's fonts. Machines without a GPU adapter skip the
//! comparisons with a message. To accept new pictures after an intended
//! change, run
//!
//! ```text
//! OPAL_UPDATE_GOLDENS=1 cargo test -p opal-render --test integration presentations::
//! ```
//!
//! and look at every changed PNG before committing it.

use std::path::{Path, PathBuf};

use opal_render::drawn::FontChoices;
use opal_render::{GpuError, HeadlessError, HeadlessRenderer, RgbaImage};

/// How far apart two channels may be before a pixel counts as different.
const PIXEL_TOLERANCE: u8 = 48;

/// How many pixels in a thousand may differ.
const DIFFERENT_PER_THOUSAND: usize = 2;

/// Small pictures keep the repository small; the shapes are what matter.
const SIZE: (u32, u32) = (640, 360);

fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/presentations")
        .join(format!("{name}.pptx"))
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/presentations")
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
    let golden = std::fs::read(&path)
        .ok()
        .and_then(|bytes| RgbaImage::from_png(&bytes).ok())
        .ok_or_else(|| {
            format!("{name}: no golden image; run with OPAL_UPDATE_GOLDENS=1 to create it")
        })?;
    if (golden.width, golden.height) != (image.width, image.height) {
        return Err(format!("{name}: the golden image is another size"));
    }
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

#[test]
fn each_test_presentation_draws_as_its_reference_pictures() {
    let mut renderer = match HeadlessRenderer::new() {
        Ok(renderer) => renderer,
        Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
            eprintln!("SKIPPED: drawing presentations needs a GPU adapter ({why})");
            return;
        }
        Err(error) => panic!("GPU set-up failed: {error}"),
    };
    let mut failures = Vec::new();
    for (name, slides) in [("text", 3), ("shapes", 2), ("pictures", 2), ("tables", 1)] {
        let deck = opal_render::drawn::deck(&file(name), 1, &FontChoices::default())
            .expect("the test file reads");
        assert_eq!(deck.slides.len(), slides, "{name}");
        assert!(
            deck.missing.iter().all(Vec::is_empty),
            "{name} is drawn in full: {:?}",
            deck.missing
        );
        for (at, slide) in deck.slides.iter().enumerate() {
            let image = renderer.render_slide(slide, SIZE.0, SIZE.1).unwrap();
            if let Err(failure) = check(&format!("{name}-{}", at + 1), &image) {
                failures.push(failure);
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_slide_says_what_it_has_that_opal_does_not_draw() {
    let deck = opal_render::drawn::deck(&file("missing"), 1, &FontChoices::default()).unwrap();
    assert_eq!(
        deck.missing,
        [
            vec!["chart", "pattern fill", "shape: cloud", "picture"],
            vec![]
        ]
    );
    // The slides are as wide as they are in the file.
    assert!((deck.aspect - 16.0 / 9.0).abs() < 1e-9);
}

#[test]
fn slides_differ_by_file_and_place_and_a_file_that_is_no_presentation_gives_none() {
    let first = opal_render::drawn::deck(&file("text"), 1, &FontChoices::default()).unwrap();
    let again = opal_render::drawn::deck(&file("text"), 1, &FontChoices::default()).unwrap();
    let changed = opal_render::drawn::deck(&file("text"), 2, &FontChoices::default()).unwrap();
    assert_eq!(first.slides[0], again.slides[0]);
    assert_ne!(first.slides[0], first.slides[1]);
    assert_ne!(first.slides[0], changed.slides[0]);
    assert!(!first.slides[0].is_empty());
    assert!(
        opal_render::drawn::deck(
            &file("make").with_extension("py"),
            1,
            &FontChoices::default()
        )
        .is_none()
    );
    assert!(
        opal_render::drawn::deck(
            Path::new("/nowhere/at/all.pptx"),
            1,
            &FontChoices::default()
        )
        .is_none()
    );
}

#[test]
fn a_presentation_says_where_each_of_its_fonts_comes_from() {
    use opal_render::drawn::{DeckFont, FontSource};
    let font = |name: &str, slides, source| DeckFont {
        name: name.to_owned(),
        slides,
        source,
    };
    // Opal's own fonts are always there; a font nobody has is missing.
    let deck = opal_render::drawn::deck(&file("missing"), 1, &FontChoices::default()).unwrap();
    assert_eq!(
        deck.fonts(),
        [
            font("Opal Nowhere Sans", 1, FontSource::Missing),
            font("Source Serif 4", 2, FontSource::Installed),
        ]
    );
    // Its item chose another font in its place: the slides are other
    // pictures, and the font is no longer missing.
    let choices = FontChoices {
        replacements: [("opal nowhere sans".to_owned(), "Inter".to_owned())].into(),
        files: Vec::new(),
    };
    let replaced = opal_render::drawn::deck(&file("missing"), 1, &choices).unwrap();
    assert_eq!(
        replaced.fonts()[0],
        font(
            "Opal Nowhere Sans",
            1,
            FontSource::Replaced("Inter".to_owned())
        )
    );
    assert_ne!(deck.slides[1], replaced.slides[1]);
    // A font file the item added serves the name the file gives it.
    let inter = opal_render::fonts::BUNDLED[0].data.to_vec();
    let added = FontChoices {
        replacements: [("Opal Nowhere Sans".to_owned(), "Inter".to_owned())].into(),
        files: vec![("Inter".to_owned(), inter.clone())],
    };
    let deck = opal_render::drawn::deck(&file("text"), 1, &added).unwrap();
    assert!(
        deck.fonts().contains(&font("Inter", 3, FontSource::Added)),
        "{:?}",
        deck.fonts()
    );
    // A file with another name serves the font it was added for.
    let other = FontChoices {
        replacements: std::collections::BTreeMap::new(),
        files: vec![("Opal Nowhere Sans".to_owned(), inter)],
    };
    let deck = opal_render::drawn::deck(&file("missing"), 1, &other).unwrap();
    assert_eq!(
        deck.fonts()[0],
        font("Opal Nowhere Sans", 1, FontSource::Added)
    );
}
