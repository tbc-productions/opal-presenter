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
//! OPAL_UPDATE_GOLDENS=1 cargo test -p opal-pptx-draw --test integration presentations::
//! ```
//!
//! and look at every changed PNG before committing it.

use std::path::{Path, PathBuf};

use opal_pptx_draw::FontChoices;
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
    for (name, slides) in [
        ("text", 11),
        ("shapes", 11),
        ("pictures", 6),
        ("tables", 1),
        ("graphs", 9),
        ("diagrams", 1),
    ] {
        let deck = opal_pptx_draw::deck(&file(name), 1, &FontChoices::default())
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
fn a_slide_with_animations_is_drawn_as_it_looks_before_each_click() {
    let mut renderer = match HeadlessRenderer::new() {
        Ok(renderer) => renderer,
        Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
            eprintln!("SKIPPED: drawing presentations needs a GPU adapter ({why})");
            return;
        }
        Err(error) => panic!("GPU set-up failed: {error}"),
    };
    let deck = opal_pptx_draw::deck(&file("builds"), 1, &FontChoices::default()).unwrap();
    // Four clicks: three bullets (the star with the third), then the note
    // goes.
    assert_eq!(deck.builds[0].len(), 4);
    let mut failures = Vec::new();
    let last = std::iter::once(&deck.slides[0]);
    for (at, slide) in deck.builds[0].iter().chain(last).enumerate() {
        let image = renderer.render_slide(slide, SIZE.0, SIZE.1).unwrap();
        if let Err(failure) = check(&format!("builds-1-click-{at}"), &image) {
            failures.push(failure);
        }
    }
    // On an output that keeps its edges clear, the slide sits whole
    // inside them, here after two clicks.
    let safe = opal_model::theme::SafeArea {
        top: 0.1,
        right: 0.05,
        bottom: 0.2,
        left: 0.25,
    };
    let inset = opal_render::Slide {
        drawn: deck.builds[0][2]
            .drawn
            .as_ref()
            .map(|drawn| drawn.inside(safe)),
        ..deck.builds[0][2].clone()
    };
    let image = renderer.render_slide(&inset, SIZE.0, SIZE.1).unwrap();
    if let Err(failure) = check("builds-1-click-2-safe", &image) {
        failures.push(failure);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // A slide with no animations has nothing to click through.
    let plain = opal_pptx_draw::deck(&file("tables"), 1, &FontChoices::default()).unwrap();
    assert!(plain.builds.iter().all(Vec::is_empty));
}

#[test]
fn a_slide_comes_in_by_morph_from_the_one_before() {
    let mut renderer = match HeadlessRenderer::new() {
        Ok(renderer) => renderer,
        Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
            eprintln!("SKIPPED: drawing presentations needs a GPU adapter ({why})");
            return;
        }
        Err(error) => panic!("GPU set-up failed: {error}"),
    };
    let deck = opal_pptx_draw::deck(&file("morph"), 1, &FontChoices::default()).unwrap();
    // The second slide comes in by Morph, over two seconds, and so do
    // the fourth and the fifth.
    assert_eq!(deck.morphs, [None, Some(2.0), None, Some(2.0), Some(2.0)]);
    assert!(deck.morphing(0, 1, 500).is_none());
    assert!(deck.morphing(1, 0, 2000).is_none());
    let mut failures = Vec::new();
    // A quarter and half of the way: the box and the picture are between
    // their two places, the ellipse is fading out and the star in.
    for millis in [500, 1000] {
        let slide = deck.morphing(1, 0, millis).expect("the slide morphs");
        let image = renderer.render_slide(&slide, SIZE.0, SIZE.1).unwrap();
        if let Err(failure) = check(&format!("morph-2-{millis}"), &image) {
            failures.push(failure);
        }
    }
    // Half of the way, word by word: each of "Grace is free" is between
    // its two places and sizes, "free" on its way to the front, and
    // "here" is fading in. Then letter by letter: each letter of LISTEN
    // is on its way to its place in SILENT.
    for index in [3, 4] {
        let slide = deck
            .morphing(index, index - 1, 1000)
            .expect("the slide morphs");
        let image = renderer.render_slide(&slide, SIZE.0, SIZE.1).unwrap();
        if let Err(failure) = check(&format!("morph-{}-1000", index + 1), &image) {
            failures.push(failure);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_slide_is_drawn_part_way_through_a_clicks_effects() {
    let mut renderer = match HeadlessRenderer::new() {
        Ok(renderer) => renderer,
        Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
            eprintln!("SKIPPED: drawing presentations needs a GPU adapter ({why})");
            return;
        }
        Err(error) => panic!("GPU set-up failed: {error}"),
    };
    let deck = opal_pptx_draw::deck(&file("builds"), 1, &FontChoices::default()).unwrap();
    // The second slide's one click plays for a second: flying, wiping,
    // zooming, floating, splitting and spinning.
    assert_eq!(deck.lengths[1], [1.0]);
    let mut failures = Vec::new();
    for millis in [0, 500] {
        let slide = deck.moving(1, 0, millis).expect("the slide has a click");
        let image = renderer.render_slide(&slide, SIZE.0, SIZE.1).unwrap();
        if let Err(failure) = check(&format!("builds-2-moving-{millis}"), &image) {
            failures.push(failure);
        }
    }
    // The third slide's lines each come in across their own width: one
    // wiping, one splitting, one fading.
    let slide = deck.moving(2, 0, 500).expect("the slide has a click");
    let image = renderer.render_slide(&slide, SIZE.0, SIZE.1).unwrap();
    if let Err(failure) = check("builds-3-lines-500", &image) {
        failures.push(failure);
    }
    // The fourth slide's shapes are each uncovered their own way.
    let slide = deck.moving(3, 0, 500).expect("the slide has a click");
    let image = renderer.render_slide(&slide, SIZE.0, SIZE.1).unwrap();
    if let Err(failure) = check("builds-4-looks-500", &image) {
        failures.push(failure);
    }
    // The fifth slide's effects start with it, with no click, and leave
    // their shapes moved, grown, turned and dimmed.
    assert_eq!(deck.builds[4].len(), 0);
    // The seventh slide's nineteen letters come an eighth of a second
    // apart.
    assert_eq!(deck.openings, [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 2.25]);
    assert!(deck.opening(0, 0).is_none());
    for (name, slide) in [
        ("builds-5-changes-500", deck.opening(4, 500).unwrap()),
        ("builds-5-changes", deck.slides[4].clone()),
        // The sixth slide's change colour: a fill, a line, words, and an
        // empty shape that fills in.
        ("builds-6-colours-500", deck.opening(5, 500).unwrap()),
        ("builds-6-colours", deck.slides[5].clone()),
        // The seventh slide's words are typed: nine letters in after a
        // second, and the second line a letter in soon after.
        ("builds-7-typed-1000", deck.opening(6, 1000).unwrap()),
        ("builds-7-typed-1300", deck.opening(6, 1300).unwrap()),
    ] {
        let image = renderer.render_slide(&slide, SIZE.0, SIZE.1).unwrap();
        if let Err(failure) = check(name, &image) {
            failures.push(failure);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Once the effects have played, it is the slide after the click.
    let after = deck.moving(1, 0, 1000).unwrap();
    let played = renderer.render_slide(&after, SIZE.0, SIZE.1).unwrap();
    let whole = renderer
        .render_slide(&deck.slides[1], SIZE.0, SIZE.1)
        .unwrap();
    assert!(
        played.pixels == whole.pixels,
        "the played slide is the whole one"
    );
    // No click, no moving.
    assert!(deck.moving(1, 1, 0).is_none());
}

#[test]
fn a_file_on_the_web_plays_and_a_page_or_a_midi_sound_does_not() {
    let deck = opal_pptx_draw::deck(&file("linked"), 1, &FontChoices::default()).unwrap();
    // The video file plays from its address, with nothing kept.
    let video = deck.media[3].as_ref().unwrap();
    assert!(video.video);
    assert_eq!(
        video.link.as_deref().and_then(opal_pptx::linked_address),
        Some("https://example.com/clips/welcome.mp4?size=large")
    );
    assert_eq!(deck.missing[3].len(), 0);
    // The online video and the MIDI sound don't, and the slide names both.
    assert!(deck.media[4].is_none());
    assert!(deck.sounds[4].is_none() && deck.others[4].is_empty());
    assert_eq!(deck.missing[4], ["online video", "MIDI sound"]);
    // Only a file on this computer is looked for when the item is added.
    assert_eq!(opal_pptx::linked_media(&file("linked")).len(), 3);
}

#[test]
fn a_linked_sound_plays_when_its_item_has_the_file() {
    const LINK: &str = "file:///D:/Music/Opening%20song.mp3";
    assert_eq!(opal_pptx::linked_media(&file("linked"))[0], LINK);
    // Without the file, nothing plays and the slide says so.
    let deck = opal_pptx_draw::deck(&file("linked"), 1, &FontChoices::default()).unwrap();
    assert!(deck.media[..3].iter().all(Option::is_none));
    assert_eq!(deck.missing[0], ["linked media"]);
    assert_eq!(deck.missing[1].len(), 0);
    // With it, the sound plays for three slides.
    let choices = FontChoices {
        links: vec![LINK.to_owned()],
        ..FontChoices::default()
    };
    let deck = opal_pptx_draw::deck(&file("linked"), 1, &choices).unwrap();
    let media = deck.media[0].as_ref().expect("the slide has a sound");
    assert!(!media.video);
    assert_eq!((media.link.as_deref(), media.slides), (Some(LINK), 3));
    assert!((media.volume - 0.8).abs() < 1e-9);
    assert_eq!(deck.missing[0].len(), 0);
}

#[test]
fn a_slide_keeps_every_video_and_sound_it_has() {
    let deck = opal_pptx_draw::deck(&file("video"), 1, &FontChoices::default()).unwrap();
    // The first slide has only its video.
    assert!(deck.sounds[0].is_none() && deck.others[0].is_empty());
    // The second plays its video, the first sound beside it, and has two
    // more sounds.
    let main = deck.media[1].as_ref().expect("the slide has a video");
    assert!(main.video);
    let beside = deck.sounds[1].as_ref().expect("a sound plays beside it");
    assert_eq!(beside.part, "ppt/media/media2.mp3");
    let others: Vec<(&str, bool)> = deck.others[1]
        .iter()
        .map(|sound| (sound.part.as_str(), sound.video))
        .collect();
    assert_eq!(
        others,
        [
            ("ppt/media/media3.mp3", false),
            ("ppt/media/media4.mp3", false)
        ]
    );
    assert_eq!(deck.all_media().count(), 7);
}

#[test]
fn two_videos_on_a_slide_both_play_behind_it() {
    let deck = opal_pptx_draw::deck(&file("video"), 1, &FontChoices::default()).unwrap();
    let first = deck.media[2].as_ref().expect("the slide has a video");
    let [second] = &deck.others[2][..] else {
        panic!("and one more: {:?}", deck.others[2].len());
    };
    assert!(first.video && second.video && first.shape != second.shape);
    let mut renderer = match HeadlessRenderer::new() {
        Ok(renderer) => renderer,
        Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
            eprintln!("SKIPPED: drawing presentations needs a GPU adapter ({why})");
            return;
        }
        Err(error) => panic!("GPU set-up failed: {error}"),
    };
    let placed = |media: &opal_pptx_draw::SlideMedia, renderer: &HeadlessRenderer| {
        let video = opal_render::VideoFrames::new(renderer.gpu());
        video.set_placement(opal_model::media::VideoPlacement {
            within: Some(opal_model::media::PageBox {
                x: media.place[0],
                y: media.place[1],
                width: media.place[2],
                height: media.place[3],
                aspect: deck.aspect,
            }),
            ..opal_model::media::VideoPlacement::default()
        });
        video.upload(&opal_render::TestPattern::new(320, 180).frame(1.0));
        video
    };
    let (left, right) = (placed(first, &renderer), placed(second, &renderer));
    let still = renderer
        .render_slide(&deck.slides[2], SIZE.0, SIZE.1)
        .unwrap();
    // Whichever is on top, the slide has a window for each.
    for (top, beneath, slide) in [(&left, &right, first), (&right, &left, second)] {
        let playing = slide.playing.clone().expect("a slide to play behind");
        let picture = opal_render::Picture::still(Some(std::sync::Arc::new(playing)));
        let over = renderer
            .render_over(&picture, &[beneath, top], SIZE.0, SIZE.1)
            .unwrap();
        let same = |x: u32, y: u32| still.pixel(x, y) == over.pixel(x, y);
        assert!(!same(160, 150) && !same(480, 150), "both videos show");
        assert!(
            same(320, 150) && same(320, 20),
            "the slide around them stays"
        );
    }
}

#[test]
fn a_video_plays_in_the_slide_drawn_beside_its_notes() {
    use opal_model::theme::{SafeArea, ThemeContent};
    let deck = opal_pptx_draw::deck(&file("video"), 1, &FontChoices::default()).unwrap();
    let media = deck.media[0].as_ref().expect("the slide has a video");
    let mut renderer = match HeadlessRenderer::new() {
        Ok(renderer) => renderer,
        Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
            eprintln!("SKIPPED: drawing presentations needs a GPU adapter ({why})");
            return;
        }
        Err(error) => panic!("GPU set-up failed: {error}"),
    };
    // Where a stage display has the slide beside its notes.
    let room = ThemeContent::stage_notes_room(SafeArea::NONE);
    let beside = |slide: &opal_render::Slide| opal_render::Slide {
        drawn: slide.drawn.as_ref().map(|drawn| drawn.inside(room)),
        ..opal_render::Slide::default()
    };
    let still = renderer
        .render_slide(&beside(&deck.slides[0]), SIZE.0, SIZE.1)
        .unwrap();
    let video = opal_render::VideoFrames::new(renderer.gpu());
    video.set_placement(opal_model::media::VideoPlacement {
        within: Some(opal_model::media::PageBox {
            x: media.place[0],
            y: media.place[1],
            width: media.place[2],
            height: media.place[3],
            aspect: deck.aspect,
        }),
        ..opal_model::media::VideoPlacement::default()
    });
    video.upload(&opal_render::TestPattern::new(320, 180).frame(1.0));
    let playing = beside(media.playing.as_ref().unwrap());
    let picture = opal_render::Picture::still(Some(std::sync::Arc::new(playing)));
    let over = renderer
        .render(&picture, Some(&video), SIZE.0, SIZE.1)
        .unwrap();
    // The slide's place on the screen, and points on it by fractions of
    // the slide.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = |x: f64, y: f64| {
        let (wide, tall) = (f64::from(SIZE.0), f64::from(SIZE.1));
        let across = room.left + x * (1.0 - room.left - room.right);
        let down = room.top + y * (1.0 - room.top - room.bottom);
        ((across * wide) as u32, (down * tall) as u32)
    };
    let same = |(x, y): (u32, u32)| still.pixel(x, y) == over.pixel(x, y);
    // The video shows in its box on the small slide, and nowhere else:
    // not on the rest of the slide, nor where the notes go.
    assert!(!same(at(0.5, 0.45)), "the video shows in its box");
    assert!(same(at(0.1, 0.45)) && same(at(0.5, 0.1)), "the slide stays");
    assert!(same((SIZE.0 * 3 / 4, SIZE.1 / 2)), "nothing beside it");
    assert_eq!(over.pixel(SIZE.0 * 3 / 4, SIZE.1 / 2), [0, 0, 0, 255]);
}

#[test]
fn a_video_has_its_place_and_a_slide_with_a_hole_to_play_behind() {
    let deck = opal_pptx_draw::deck(&file("video"), 1, &FontChoices::default()).unwrap();
    let media = deck.media[0].as_ref().expect("the slide has a video");
    assert!(media.video && !media.looped);
    assert_eq!(media.part, "ppt/media/media1.mp4");
    assert!((media.trim.0 - 0.5).abs() < 1e-9 && media.trim.1 == 0.0);
    // The middle half of the slide, each way.
    for (found, wanted) in media.place.iter().zip([0.25, 0.25, 0.5, 0.5]) {
        assert!((found - wanted).abs() < 1e-9, "{:?}", media.place);
    }
    let playing = media
        .playing
        .as_ref()
        .expect("a video has a slide to play behind");
    assert_ne!(playing, &deck.slides[0]);
    let mut renderer = match HeadlessRenderer::new() {
        Ok(renderer) => renderer,
        Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
            eprintln!("SKIPPED: drawing presentations needs a GPU adapter ({why})");
            return;
        }
        Err(error) => panic!("GPU set-up failed: {error}"),
    };
    let still = renderer
        .render_slide(&deck.slides[0], SIZE.0, SIZE.1)
        .unwrap();
    // A test pattern for the video, placed where the file puts it.
    let video = opal_render::VideoFrames::new(renderer.gpu());
    video.set_placement(opal_model::media::VideoPlacement {
        within: Some(opal_model::media::PageBox {
            x: media.place[0],
            y: media.place[1],
            width: media.place[2],
            height: media.place[3],
            aspect: deck.aspect,
        }),
        ..opal_model::media::VideoPlacement::default()
    });
    video.upload(&opal_render::TestPattern::new(320, 180).frame(1.0));
    let picture = opal_render::Picture::still(Some(std::sync::Arc::new(playing.clone())));
    let over = renderer
        .render(&picture, Some(&video), SIZE.0, SIZE.1)
        .unwrap();
    // The video shows only in its box; the rest of the slide, and the
    // caption drawn over the video's lower edge, are as they were.
    let same = |x: u32, y: u32| still.pixel(x, y) == over.pixel(x, y);
    assert!(!same(320, 150), "the video shows in its box");
    assert!(same(40, 150) && same(320, 20), "the slide around it stays");
    assert!(same(180, 262), "the caption stays over the video");
    check("video-playing-1", &over).unwrap();
    check("video-1", &still).unwrap();
}

#[test]
fn a_slide_says_what_it_has_that_opal_does_not_draw() {
    let deck = opal_pptx_draw::deck(&file("missing"), 1, &FontChoices::default()).unwrap();
    assert_eq!(
        deck.missing,
        [
            vec!["chart", "pattern fill", "shape: gear60", "picture"],
            vec![]
        ]
    );
    // The slides are as wide as they are in the file.
    assert!((deck.aspect - 16.0 / 9.0).abs() < 1e-9);
}

#[test]
fn slides_differ_by_file_and_place_and_a_file_that_is_no_presentation_gives_none() {
    let first = opal_pptx_draw::deck(&file("text"), 1, &FontChoices::default()).unwrap();
    let again = opal_pptx_draw::deck(&file("text"), 1, &FontChoices::default()).unwrap();
    let changed = opal_pptx_draw::deck(&file("text"), 2, &FontChoices::default()).unwrap();
    assert_eq!(first.slides[0], again.slides[0]);
    assert_ne!(first.slides[0], first.slides[1]);
    assert_ne!(first.slides[0], changed.slides[0]);
    assert!(!first.slides[0].is_empty());
    assert!(
        opal_pptx_draw::deck(
            &file("make").with_extension("py"),
            1,
            &FontChoices::default()
        )
        .is_none()
    );
    assert!(
        opal_pptx_draw::deck(
            Path::new("/nowhere/at/all.pptx"),
            1,
            &FontChoices::default()
        )
        .is_none()
    );
}

#[test]
fn a_presentation_says_where_each_of_its_fonts_comes_from() {
    use opal_pptx_draw::{DeckFont, FontSource};
    let font = |name: &str, slides, source| DeckFont {
        name: name.to_owned(),
        slides,
        source,
    };
    // Opal's own fonts are always there; a font nobody has is missing.
    let deck = opal_pptx_draw::deck(&file("missing"), 1, &FontChoices::default()).unwrap();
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
        links: Vec::new(),
    };
    let replaced = opal_pptx_draw::deck(&file("missing"), 1, &choices).unwrap();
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
        links: Vec::new(),
    };
    let deck = opal_pptx_draw::deck(&file("text"), 1, &added).unwrap();
    assert!(
        deck.fonts().contains(&font("Inter", 11, FontSource::Added)),
        "{:?}",
        deck.fonts()
    );
    // A file with another name serves the font it was added for.
    let other = FontChoices {
        replacements: std::collections::BTreeMap::new(),
        files: vec![("Opal Nowhere Sans".to_owned(), inter)],
        links: Vec::new(),
    };
    let deck = opal_pptx_draw::deck(&file("missing"), 1, &other).unwrap();
    assert_eq!(
        deck.fonts()[0],
        font("Opal Nowhere Sans", 1, FontSource::Added)
    );
}

#[test]
fn a_damaged_presentation_is_drawn_as_far_as_it_can_be() {
    let mut renderer = match HeadlessRenderer::new() {
        Ok(renderer) => renderer,
        Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
            eprintln!("SKIPPED: drawing presentations needs a GPU adapter ({why})");
            return;
        }
        Err(error) => panic!("GPU set-up failed: {error}"),
    };
    // Its places, sizes, angles and text sizes are far too large, too
    // small, or not numbers at all.
    let deck = opal_pptx_draw::deck(&file("damaged"), 1, &FontChoices::default())
        .expect("the test file reads");
    assert_eq!(deck.slides.len(), 1);
    // As a thumbnail, and as large as an output.
    for (width, height) in [SIZE, (1920, 1080)] {
        let image = renderer
            .render_slide(&deck.slides[0], width, height)
            .unwrap();
        assert_eq!((image.width, image.height), (width, height));
        // Its sound parts are there: the slide isn't one flat colour.
        let first = &image.pixels[..4];
        assert!(
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel != first)
        );
        if (width, height) == SIZE {
            check("damaged-1", &image).unwrap();
        }
    }
}
