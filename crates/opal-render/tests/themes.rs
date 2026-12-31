//! Themes drawn end to end: an item laid out with a theme, its backdrop
//! and foreground drawn and composited at several screen shapes.
//!
//! Machines without a GPU adapter (some CI runners) skip the drawing tests
//! with a message; the deck-building tests need no GPU.
//!
//! Set `OPAL_THEME_RENDERS=<folder>` to also write each render as a PNG
//! there, for looking at by eye.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use opal_model::style::NoStyles;
use opal_model::theme::ThemeSource;
use opal_model::{Item, Kind};
use opal_render::text::TextLayout;
use opal_render::{
    DeckSource, GpuError, HeadlessError, HeadlessRenderer, NoAssets, RgbaImage, Slide, SlideLook,
    ThemePart, ThemeSpec, build_deck,
};

const ASPECTS: [(&str, u32, u32); 5] = [
    ("16x9", 640, 360),
    ("4x3", 480, 360),
    ("16x10", 576, 360),
    ("32x9", 1280, 360),
    ("9x16", 360, 640),
];

fn renderer() -> Option<&'static Mutex<HeadlessRenderer>> {
    static RENDERER: OnceLock<Option<Mutex<HeadlessRenderer>>> = OnceLock::new();
    RENDERER
        .get_or_init(|| match HeadlessRenderer::new() {
            Ok(renderer) => Some(Mutex::new(renderer)),
            Err(HeadlessError::Gpu(GpuError::NoAdapter(why))) => {
                eprintln!("SKIPPED: theme drawing needs a GPU adapter and none was found ({why})");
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

fn theme(name: &str) -> Arc<ThemeSpec> {
    ThemeSpec::from_item(&example(name), ThemeSource::Item, Arc::new(NoAssets)).unwrap()
}

fn deck(
    text: &mut TextLayout,
    theme: &Arc<ThemeSpec>,
    item: &Item,
    size: (u32, u32),
) -> Vec<Slide> {
    let resolved = item.resolve(None, None).unwrap();
    build_deck(
        Some(text),
        theme,
        &DeckSource {
            item,
            slides: &resolved.slides,
            library: &NoStyles,
            licence: Some("1234567"),
            footer: None,
            look: &SlideLook::default(),
            safe: opal_model::theme::SafeArea::NONE,
            clock: None,
        },
        &[size],
    )
}

fn save(name: &str, image: &RgbaImage) {
    if let Some(folder) = std::env::var_os("OPAL_THEME_RENDERS") {
        let folder = Path::new(&folder);
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join(format!("{name}.png")), image.to_png().unwrap()).unwrap();
    }
}

fn pixel(image: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * image.width + x) * 4) as usize;
    image.pixels[at..at + 4].try_into().unwrap()
}

/// A slide that draws itself as plain red.
#[derive(Debug)]
struct Red;

impl opal_render::Drawn for Red {
    fn key(&self) -> u64 {
        7
    }

    fn scene(&self, _text: &mut TextLayout, width: u32, height: u32) -> vello::Scene {
        use vello::kurbo::{Affine, Rect};
        let mut scene = vello::Scene::new();
        scene.fill(
            vello::peniko::Fill::NonZero,
            Affine::IDENTITY,
            vello::peniko::Color::from_rgba8(255, 0, 0, 255),
            None,
            &Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
        );
        scene
    }
}

#[test]
fn stage_notes_draw_over_a_slide_drawn_where_its_picture_goes() {
    use opal_model::theme::{SafeArea, ThemeContent};
    let Some(renderer) = renderer() else {
        return;
    };
    let mut renderer = renderer.lock().unwrap();
    let (width, height) = (640, 360);
    // The stage layout with no picture of the slide and nothing behind.
    let around = ThemeContent::stage_notes_around(None, "Pause here.", "2 / 5");
    let spec = ThemeSpec::new(
        None,
        "Slide picture",
        around,
        ThemeSource::Output,
        Arc::new(NoAssets),
    );
    let item = example("amazing-grace.opal");
    let around = renderer
        .text(|text| deck(text, &spec, &item, (width, height)))
        .remove(0);
    // The slide draws itself where the picture would be.
    let room = ThemeContent::stage_notes_room(SafeArea::NONE);
    let slide = Slide {
        drawn: Some(opal_render::DrawnSlide::new(Arc::new(Red)).inside(room)),
        footer: Some(Arc::new(around)),
        ..Slide::default()
    };
    let image = renderer.render_slide(&slide, width, height).unwrap();
    save("stage-notes-around", &image);
    // The slide shows in its frame, uncovered; the notes are beside it;
    // and nothing else is drawn.
    assert_eq!(pixel(&image, 153, 122), [255, 0, 0, 255]);
    assert_eq!(pixel(&image, 30, 56), [255, 0, 0, 255]);
    assert_eq!(pixel(&image, 620, 350), [0, 0, 0, 255]);
    assert_eq!(pixel(&image, 290, 122), [0, 0, 0, 255]);
    let notes = (55..140)
        .flat_map(|y| (310..610).map(move |x| (x, y)))
        .any(|(x, y)| pixel(&image, x, y)[1] > 200);
    assert!(notes, "the notes are drawn beside the slide");
}

#[test]
fn every_slide_has_a_theme_and_a_shared_backdrop() {
    let mut text = TextLayout::new();
    let theme = theme("opal-light.opal");
    let item = example("amazing-grace.opal");
    let slides = deck(&mut text, &theme, &item, (1920, 1080));
    assert_ne!(slides.len(), 0);
    for slide in &slides {
        let foreground = slide.theme.as_ref().unwrap();
        assert_eq!(foreground.part, ThemePart::Foreground);
        let backdrop = slide.backdrop.as_ref().unwrap();
        assert_eq!(backdrop.theme.as_ref().unwrap().part, ThemePart::Backdrop);
        assert!(!slide.is_empty() && !backdrop.is_empty());
    }
    // Without per-slide changes, every slide shares one backdrop, so a
    // transition leaves it still.
    let first = slides[0].backdrop.as_ref().unwrap();
    assert!(
        slides
            .iter()
            .all(|slide| Arc::ptr_eq(slide.backdrop.as_ref().unwrap(), first))
    );
    // Slides are numbered across the item.
    let count = slides.len();
    let last = slides.last().unwrap().theme.as_ref().unwrap();
    assert_eq!(last.target.number, Some((count, count)));
    assert_eq!(last.target.kind, Some(Kind::Song));
}

#[test]
fn foregrounds_differ_but_keys_are_stable() {
    let mut text = TextLayout::new();
    let theme = theme("opal-light.opal");
    let item = example("amazing-grace.opal");
    let a = deck(&mut text, &theme, &item, (1920, 1080));
    let b = deck(&mut text, &theme, &item, (1920, 1080));
    assert_eq!(a[0].cache_key(), b[0].cache_key());
    assert_ne!(a[0].cache_key(), a[1].cache_key());
}

#[test]
fn the_transition_comes_from_the_theme() {
    let mut text = TextLayout::new();
    let theme = theme("opal-dark.opal");
    let item = example("amazing-grace.opal");
    let slides = deck(&mut text, &theme, &item, (1920, 1080));
    let transition = slides[0].theme.as_ref().unwrap().transition();
    assert_eq!(transition.kind, opal_render::TransitionKind::Fade);
    assert!((transition.duration.as_secs_f64() - 0.6).abs() < 1e-6);
}

#[test]
fn themes_draw_at_every_aspect() {
    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let item = example("amazing-grace.opal");
    for name in ["opal-light.opal", "opal-dark.opal", "lower-third.opal"] {
        let theme = theme(name);
        let background = theme
            .content
            .background
            .as_deref()
            .and_then(opal_render::Rgba::parse_hex);
        for (aspect, width, height) in ASPECTS {
            let slides = renderer.text(|text| deck(text, &theme, &item, (width, height)));
            let image = renderer.render_slide(&slides[0], width, height).unwrap();
            save(
                &format!("{}-{aspect}", name.trim_end_matches(".opal")),
                &image,
            );
            // The theme's background shows in the top-left corner, where no
            // theme puts text.
            if let Some(background) = background
                && background.0[3] == 255
            {
                let corner = pixel(&image, 2, 2);
                for (got, want) in corner.iter().zip(background.0) {
                    assert!(
                        got.abs_diff(want) <= 24,
                        "{name} at {aspect}: corner {corner:?}, background {background:?}"
                    );
                }
            }
            // Some text was drawn: plenty of pixels differ from the corner.
            let corner = pixel(&image, 2, 2);
            let differing = image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p.iter().zip(corner).any(|(a, b)| a.abs_diff(b) > 64))
                .count();
            assert!(
                differing > (width * height / 400) as usize,
                "{name} at {aspect}: only {differing} pixels differ from the background"
            );
        }
    }
}

/// The sizes starter themes are checked at: small, so the goldens stay
/// small, but every screen shape.
const GOLDEN_ASPECTS: [(&str, u32, u32); 5] = [
    ("16x9", 320, 180),
    ("4x3", 240, 180),
    ("16x10", 288, 180),
    ("32x9", 640, 180),
    ("9x16", 180, 320),
];

/// How far a channel may differ before a pixel counts as different (GPUs
/// round antialiased edges differently).
const PIXEL_TOLERANCE: u8 = 48;

/// How many pixels in a thousand may differ.
const DIFFERENT_PER_THOUSAND: usize = 4;

/// The default starter theme without section labels, so tests measure
/// only the words.
fn words_only_starter() -> Item {
    let mut theme = opal_model::theme::default_starter();
    if let opal_model::Body::Theme { content, .. } = &mut theme.body {
        content.song = None;
    }
    theme
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/themes")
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

fn starter(item: &Item) -> Arc<ThemeSpec> {
    ThemeSpec::from_item(item, ThemeSource::Default, Arc::new(NoAssets)).unwrap()
}

/// Every starter theme, drawing the first slide of a song with a CCLI
/// number at every screen shape, compared with its golden image. Run with
/// `OPAL_UPDATE_GOLDENS=1` to redraw the goldens after a deliberate change.
#[test]
fn starter_themes_match_their_goldens() {
    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let update = std::env::var_os("OPAL_UPDATE_GOLDENS").is_some();
    let mut song = example("amazing-grace.opal");
    if let opal_model::Body::Song { core, .. } = &mut song.body {
        core.ccli = Some("22025".into());
    }
    let mut failures = Vec::new();
    for theme in opal_model::theme::starters() {
        let spec = starter(&theme);
        let name = opal_model::slug::slug(&theme.title);
        for (aspect, width, height) in GOLDEN_ASPECTS {
            let slides = renderer.text(|text| deck(text, &spec, &song, (width, height)));
            let image = renderer.render_slide(&slides[0], width, height).unwrap();
            save(&format!("starter-{name}-{aspect}"), &image);
            let file = format!("{name}-{aspect}.png");
            let path = golden_dir().join(&file);
            if update {
                std::fs::create_dir_all(golden_dir()).unwrap();
                std::fs::write(&path, image.to_png().unwrap()).unwrap();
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
            if different > allowed {
                let actual = Path::new(env!("CARGO_TARGET_TMPDIR")).join(&file);
                std::fs::write(&actual, image.to_png().unwrap()).unwrap();
                failures.push(format!(
                    "{file}: {different} pixels differ (at most {allowed} may); drew {}",
                    actual.display()
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The same theme keeps its proportions from 720p to 4K: every layer's
/// box and every text size, as fractions of the screen, are the same.
#[test]
fn starter_themes_keep_their_proportions_at_any_resolution() {
    use opal_render::ThemeTarget;
    let song = example("amazing-grace.opal");
    for theme in opal_model::theme::starters() {
        let spec = starter(&theme);
        let target = Arc::new(ThemeTarget::item(&song, Some("1234567")));
        let part = opal_render::SlideTheme::new(spec, target, ThemePart::Foreground);
        for (small, large) in [
            ((1280, 720), (3840, 2160)),
            ((960, 720), (2880, 2160)),
            ((1440, 405), (5760, 1620)),
            ((720, 1280), (2160, 3840)),
        ] {
            let a = part.lay_out(small.0, small.1);
            let b = part.lay_out(large.0, large.1);
            let scale = f64::from(large.1) / f64::from(small.1);
            for (la, lb) in a.visible().zip(b.visible()) {
                assert_eq!(la.id, lb.id);
                let close = |x: f64, y: f64| (x * scale - y).abs() < 0.01 * scale.max(1.0);
                assert!(
                    close(la.rect.x, lb.rect.x)
                        && close(la.rect.y, lb.rect.y)
                        && close(la.rect.width, lb.rect.width)
                        && close(la.rect.height, lb.rect.height),
                    "{}: layer {} moves between {small:?} and {large:?}",
                    theme.title,
                    la.id
                );
                if let (
                    opal_model::theme::layout::LayerContent::Text(ta),
                    opal_model::theme::layout::LayerContent::Text(tb),
                ) = (&la.content, &lb.content)
                {
                    assert!(
                        close(ta.format.size, tb.format.size),
                        "{}: text in {} changes size",
                        theme.title,
                        la.id
                    );
                }
            }
        }
    }
}

/// Starter themes keep their words off the edges of the screen at every
/// shape, even with no safe area set: no text box comes closer to the left
/// or right than 3% of the shorter side, and a Bible theme's boxes keep that
/// distance from the top and bottom too.
#[test]
fn starter_themes_keep_text_off_the_edges() {
    use opal_render::ThemeTarget;
    let song = example("amazing-grace.opal");
    for theme in opal_model::theme::starters() {
        let spec = starter(&theme);
        let bible = spec.content.use_for == opal_model::theme::ThemeUse::Bible;
        let target = Arc::new(ThemeTarget::item(&song, Some("1234567")));
        let part = opal_render::SlideTheme::new(spec, target, ThemePart::Foreground);
        for (width, height) in [(1280, 720), (960, 720), (1440, 405), (720, 1280)] {
            let margin = 0.03 * f64::from(width.min(height));
            let layout = part.lay_out(width, height);
            for layer in layout.visible() {
                if !matches!(
                    layer.content,
                    opal_model::theme::layout::LayerContent::Text(_)
                ) {
                    continue;
                }
                let r = layer.rect;
                let clear_sides = r.x >= margin && r.x + r.width <= f64::from(width) - margin;
                let clear_ends = r.y >= margin && r.y + r.height <= f64::from(height) - margin;
                assert!(
                    clear_sides && (!bible || clear_ends),
                    "{}: layer {} at {width}×{height} is {r:?}, within {margin} of an edge",
                    theme.title,
                    layer.id
                );
            }
        }
    }
}

/// Compares `image` with the golden `file`, or writes it with
/// `OPAL_UPDATE_GOLDENS=1`. Returns what went wrong.
fn check_golden(file: &str, image: &RgbaImage) -> Option<String> {
    let path = golden_dir().join(file);
    if std::env::var_os("OPAL_UPDATE_GOLDENS").is_some() {
        std::fs::create_dir_all(golden_dir()).unwrap();
        std::fs::write(&path, image.to_png().unwrap()).unwrap();
        return None;
    }
    let Some(golden) = decode(&path) else {
        return Some(format!(
            "{file}: no golden image; run with OPAL_UPDATE_GOLDENS=1 to create it"
        ));
    };
    if (golden.width, golden.height) != (image.width, image.height) {
        return Some(format!(
            "{file}: golden is {}×{}",
            golden.width, golden.height
        ));
    }
    let different = differing(&golden, image);
    let allowed = (image.width * image.height) as usize * DIFFERENT_PER_THOUSAND / 1000;
    (different > allowed).then(|| {
        let actual = Path::new(env!("CARGO_TARGET_TMPDIR")).join(file);
        std::fs::write(&actual, image.to_png().unwrap()).unwrap();
        format!(
            "{file}: {different} pixels differ (at most {allowed} may); drew {}",
            actual.display()
        )
    })
}

/// A theme changed as the theme editor changes it: a linear gradient at an
/// angle, gold words with a thick red outline and a hard blue shadow, a
/// footer in capitals. Each effect is checked by its colour, and the whole
/// against goldens.
#[test]
fn theme_editor_effects_draw_as_set() {
    use opal_model::theme::edit::{self, Background, BackgroundKind};
    use serde_json::json;

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let mut theme = words_only_starter();
    let mut gradient = edit::starting_gradient("#1C3F94");
    gradient.angle = Some(135.0);
    gradient.stops[1].color = "#0B1020".into();
    let mut background = Background::new(BackgroundKind::Gradient);
    background.gradient = Some(gradient);
    edit::set_background(&mut theme, background).unwrap();
    let content = edit::content_mut(&mut theme).unwrap();
    edit::change_layer(
        content,
        "lyrics",
        &json!({"format": {
            "color": "#FFD36E",
            "outline": {"width": 0.06, "color": "#FF0000"},
            "shadow": {"color": "#0000FF", "x": 0.15, "y": 0.15, "blur": 0},
            "align": "start",
        }}),
    )
    .unwrap();
    edit::change_layer(content, "copyright", &json!({"format": {"caps": "all"}})).unwrap();
    let spec = starter(&theme);
    let song = example("amazing-grace.opal");
    let mut failures = Vec::new();
    for (aspect, width, height) in [("16x9", 640, 360), ("4x3", 480, 360)] {
        let slides = renderer.text(|text| deck(text, &spec, &song, (width, height)));
        let image = renderer.render_slide(&slides[0], width, height).unwrap();
        save(&format!("theme-editor-effects-{aspect}"), &image);
        let count = |want: fn([u8; 4]) -> bool| {
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| want(**p))
                .count()
        };
        let red = count(|[r, g, b, _]| r > 200 && g < 60 && b < 60);
        let blue = count(|[r, g, b, _]| b > 200 && r < 60 && g < 60);
        let gold = count(|[r, g, b, _]| r > 220 && (180..230).contains(&g) && b < 140);
        assert!(
            red > 200,
            "{aspect}: the outline is missing ({red} red pixels)"
        );
        assert!(
            blue > 200,
            "{aspect}: the shadow is missing ({blue} blue pixels)"
        );
        assert!(
            gold > 200,
            "{aspect}: the words are missing ({gold} gold pixels)"
        );
        // The gradient runs from the top left (lighter) to the bottom right.
        let corner = |x: u32, y: u32| {
            let [r, g, b, _] = pixel(&image, x, y);
            u32::from(r) + u32::from(g) + u32::from(b)
        };
        assert!(
            corner(2, 2) > corner(width - 3, height - 3) + 40,
            "{aspect}: the gradient doesn't run from the top left"
        );
        if let Some(failure) = check_golden(&format!("theme-editor-effects-{aspect}.png"), &image) {
            failures.push(failure);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_cover_slide_comes_first_whole_with_the_computers_footer_on_the_rest() {
    let mut text = TextLayout::new();
    let theme = theme("opal-light.opal");
    let item = example("amazing-grace.opal");
    let mut slides = item.resolve(None, None).unwrap().slides;
    let count = slides.len();
    slides.insert(0, opal_model::cover::slide(&item).unwrap());
    let deck = build_deck(
        Some(&mut text),
        &theme,
        &DeckSource {
            item: &item,
            slides: &slides,
            library: &NoStyles,
            licence: Some("1234567"),
            footer: Some("{title} · {licence}"),
            look: &SlideLook::default(),
            safe: opal_model::theme::SafeArea::NONE,
            clock: None,
        },
        &[(1920, 1080)],
    );
    assert!(deck.len() > count);
    let cover = deck[0].theme.as_ref().unwrap();
    assert!(cover.target.cover);
    // The cover keeps its own size, and the words after it are not covers.
    assert!(deck[0].size_group.is_none());
    assert!(!deck[1].theme.as_ref().unwrap().target.cover);
    let footer = deck[1]
        .theme
        .as_ref()
        .unwrap()
        .target
        .footer
        .clone()
        .unwrap();
    assert_eq!(footer.template.as_deref(), Some("{title} · {licence}"));
}

/// A slide's own background and text box, set in the song editor, reach
/// the picture: the second slide has a red background with its words in
/// the left part of the screen, turned a little, and the first keeps the
/// theme's.
#[test]
fn a_slides_own_background_and_text_box_reach_the_picture() {
    use opal_model::theme::item_edit::{Scope, change_overrides};
    use serde_json::json;

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let file = json!({
        "format": "opal-item", "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7f11", "kind": "song",
        "title": "Sample", "core": {}, "metadata": {},
        "content": {"sections": [
            {"id": "v1", "type": "verse", "slides": [["Amber river morning"], ["Amber river morning"]]}
        ]}
    });
    let mut song = Item::from_slice(&serde_json::to_vec(&file).unwrap())
        .unwrap()
        .item;
    let slide = Scope::Slide {
        section: "v1".into(),
        index: 1,
    };
    change_overrides(
        &mut song,
        &slide,
        &json!({
            "background": {"kind": "colour", "color": "#C00000"},
            "layers": {"lyrics": {
                "rotation": 4,
                "frame": {"x": {"anchor": "start", "size": 0.4}},
                "format": {"color": "#FFD36E", "shadow": {"color": "#00000000"}}
            }}
        }),
    )
    .unwrap();
    let spec = starter(&opal_model::theme::default_starter());
    let (width, height) = (640, 360);
    let slides = renderer.text(|text| deck(text, &spec, &song, (width, height)));
    let plain = renderer.render_slide(&slides[0], width, height).unwrap();
    let changed = renderer.render_slide(&slides[1], width, height).unwrap();
    save("slide-own-background", &changed);

    let [r, g, b, _] = pixel(&changed, 4, height - 4);
    assert!(r > 150 && g < 40 && b < 40, "the slide's red: {r} {g} {b}");
    let [r, ..] = pixel(&plain, 4, height - 4);
    assert!(r < 60, "the other slide keeps the theme's background");

    let gold = |image: &RgbaImage, from: u32, to: u32| {
        (0..height)
            .flat_map(|y| (from..to).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let [r, g, b, _] = pixel(image, x, y);
                r > 220 && (180..230).contains(&g) && b < 140
            })
            .count()
    };
    assert!(
        gold(&changed, 0, width / 2) > 100,
        "the words are on the left"
    );
    assert_eq!(
        gold(&changed, width * 3 / 4, width),
        0,
        "and not on the right"
    );
}

/// A text box far narrower than its words, with lines evened out, still
/// draws (each word on a line of its own, running past the box).
#[test]
fn a_box_narrower_than_a_word_still_draws() {
    use opal_model::theme::item_edit::{Scope, change_overrides};
    use serde_json::json;

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let file = json!({
        "format": "opal-item", "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7f12", "kind": "song",
        "title": "Sample", "core": {}, "metadata": {},
        "content": {"sections": [
            {"id": "v1", "type": "verse", "slides": [["Amber river morning lantern", "Quiet harbour evening"]]}
        ]}
    });
    let mut song = Item::from_slice(&serde_json::to_vec(&file).unwrap())
        .unwrap()
        .item;
    change_overrides(
        &mut song,
        &Scope::Item,
        &json!({"layers": {"lyrics": {
            "frame": {"x": {"size": 0.05, "min": 0, "max": 1, "start": 0.45, "end": 0.45}},
            "format": {"size": 0.3}
        }}}),
    )
    .unwrap();
    let spec = starter(&opal_model::theme::default_starter());
    let slides = renderer.text(|text| deck(text, &spec, &song, (640, 360)));
    renderer.render_slide(&slides[0], 640, 360).unwrap();
}

/// The footer stays still through a transition unless the theme says it
/// takes part: half-way through a slide, it is already the new slide's,
/// where it will end; animated, it has moved with the rest.
#[test]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the footer's box, within the picture"
)]
fn the_footer_stays_still_unless_the_theme_animates_it() {
    use opal_model::theme::edit;
    use opal_render::{Direction, Easing, Picture, Transition, TransitionKind};
    use serde_json::json;

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let song = example("amazing-grace.opal");
    let (w, h) = (640, 360);
    let mut moved = Vec::new();
    for animate in [false, true] {
        let mut theme = words_only_starter();
        let mut transition = json!({"type": "slide", "duration": 0.5, "direction": "left"});
        if animate {
            transition["animateFooter"] = json!(true);
        }
        let content = edit::content_mut(&mut theme).unwrap();
        edit::change_theme(content, &json!({ "transition": transition })).unwrap();
        let spec = starter(&theme);
        let slides = renderer.text(|text| deck(text, &spec, &song, (w, h)));
        assert!(slides.len() >= 2);
        assert_eq!(slides[1].footer.is_some(), !animate, "animate {animate}");
        let (from, to) = (Arc::new(slides[0].clone()), Arc::new(slides[1].clone()));
        let footer = to
            .theme
            .as_ref()
            .unwrap()
            .lay_out(w, h)
            .placeholder(&opal_model::theme::Placeholder::Copyright)
            .map(|layer| layer.rect)
            .expect("the starter theme has a footer");
        let end = renderer
            .render(&Picture::still(Some(to.clone())), None, w, h)
            .unwrap();
        let middle = renderer
            .render(
                &Picture {
                    from: Some(from),
                    mix: 0.5,
                    transition: Transition {
                        easing: Easing::Linear,
                        ..Transition::new(
                            TransitionKind::Slide(Direction::Left),
                            std::time::Duration::from_millis(500),
                        )
                    },
                    ..Picture::still(Some(to))
                },
                None,
                w,
                h,
            )
            .unwrap();
        save(&format!("footer-middle-animated-{animate}"), &middle);
        let (x0, y0) = (footer.x.max(0.0) as u32, footer.y.max(0.0) as u32);
        let x1 = ((footer.x + footer.width) as u32).min(w);
        let y1 = ((footer.y + footer.height) as u32).min(h);
        let mut differing = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let (a, b) = (pixel(&middle, x, y), pixel(&end, x, y));
                if a.iter().zip(b).any(|(p, q)| p.abs_diff(q) > 2) {
                    differing += 1;
                }
            }
        }
        moved.push(differing);
    }
    assert_eq!(moved[0], 0, "still, the footer is already the new slide's");
    assert!(moved[1] > 50, "animated, the footer moves: {moved:?}");
}

/// A still footer that changes (a new item) fades from the old one to the
/// new one over the slide's transition, not at once.
#[test]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the footer's box, within the picture"
)]
fn a_changed_footer_fades_with_the_slide() {
    use opal_render::{Easing, Picture, Transition, TransitionKind};

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let (w, h) = (640, 360);
    let first = example("amazing-grace.opal");
    let mut second = first.clone();
    second.title = "How Great Thou Art".into();
    if let opal_model::Body::Song { core, .. } = &mut second.body {
        core.copyright = Some("Public domain, written long ago".into());
    }
    let theme = opal_model::theme::default_starter();
    let spec = starter(&theme);
    let (from, to) = renderer.text(|text| {
        (
            deck(text, &spec, &first, (w, h)).remove(0),
            deck(text, &spec, &second, (w, h)).remove(0),
        )
    });
    assert!(from.footer.is_some() && from.footer != to.footer);
    let (from, to) = (Arc::new(from), Arc::new(to));
    let footer = to
        .theme
        .as_ref()
        .unwrap()
        .lay_out(w, h)
        .placeholder(&opal_model::theme::Placeholder::Copyright)
        .map(|layer| layer.rect)
        .expect("the starter theme has a footer");
    let mut render = |picture: &Picture| renderer.render(picture, None, w, h).unwrap();
    let start = render(&Picture::still(Some(from.clone())));
    let end = render(&Picture::still(Some(to.clone())));
    let middle = render(&Picture {
        from: Some(from),
        mix: 0.5,
        transition: Transition {
            easing: Easing::Linear,
            ..Transition::new(TransitionKind::Fade, std::time::Duration::from_millis(500))
        },
        ..Picture::still(Some(to))
    });
    save("footer-changed-middle", &middle);
    let (x0, y0) = (footer.x.max(0.0) as u32, footer.y.max(0.0) as u32);
    let x1 = ((footer.x + footer.width) as u32).min(w);
    let y1 = ((footer.y + footer.height) as u32).min(h);
    let differing = |other: &opal_render::RgbaImage| {
        let mut count = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let (a, b) = (pixel(&middle, x, y), pixel(other, x, y));
                if a.iter().zip(b).any(|(p, q)| p.abs_diff(q) > 2) {
                    count += 1;
                }
            }
        }
        count
    };
    let (from_start, from_end) = (differing(&start), differing(&end));
    assert!(
        from_start > 50 && from_end > 50,
        "halfway, the footer is neither the old one nor the new one: {from_start}, {from_end}"
    );
}

/// Every picture asked for is the same small green one.
#[derive(Debug)]
struct GreenPictures(Arc<Vec<u8>>);

impl opal_render::AssetSource for GreenPictures {
    fn read(&self, _asset: &opal_model::AssetRef) -> Option<Arc<Vec<u8>>> {
        Some(self.0.clone())
    }
}

/// Turning a slide's footer off and on again, as the song editor's slide
/// properties do, keeps its background: a picture still draws (with the
/// same renderer throughout, as the editor keeps one), a colour still
/// fills the screen, and a video is still the slide's background. The
/// footer turned off draws nothing at all, which once left the renderer
/// with no pictures.
#[test]
fn a_slides_background_stays_when_its_footer_goes_off_and_on() {
    use opal_model::theme::item_edit::{Scope, change_overrides};
    use opal_model::theme::layout::LayerContent;
    use serde_json::json;

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let green = RgbaImage {
        width: 8,
        height: 8,
        pixels: [0, 200, 0, 255].repeat(64),
    };
    let assets = Arc::new(GreenPictures(Arc::new(green.to_png().unwrap())));
    let spec = ThemeSpec::from_item(
        &opal_model::theme::default_starter(),
        ThemeSource::Default,
        assets,
    )
    .unwrap();
    let file = json!({
        "format": "opal-item", "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7f12", "kind": "song",
        "title": "Sample", "core": {}, "metadata": {},
        "content": {"sections": [
            {"id": "v1", "type": "verse", "slides": [["Amber river morning"], ["Quiet harbour evening"]]}
        ]}
    });
    let picture = "blake3:aa0000000000000000000000000000000000000000000000000000000000000a";
    let video = "blake3:bb0000000000000000000000000000000000000000000000000000000000000b";
    let (width, height) = (640, 360);
    for scope in [
        Scope::Slide {
            section: "v1".into(),
            index: 1,
        },
        Scope::Section("v1".into()),
        Scope::Item,
    ] {
        for (kind, background) in [
            ("picture", json!({"kind": "picture", "asset": picture})),
            ("colour", json!({"kind": "colour", "color": "#00C800"})),
            ("video", json!({"kind": "video", "asset": video})),
        ] {
            let mut song = Item::from_slice(&serde_json::to_vec(&file).unwrap())
                .unwrap()
                .item;
            change_overrides(&mut song, &scope, &json!({ "background": background })).unwrap();
            for footer in [None, Some(false), Some(true), Some(false), Some(true)] {
                if let Some(on) = footer {
                    change_overrides(&mut song, &scope, &json!({ "footer": on })).unwrap();
                }
                let slides = renderer.text(|text| deck(text, &spec, &song, (width, height)));
                let slide = &slides[1];
                let case = format!("{kind} for {scope:?}, footer {footer:?}");
                let copyright = slide
                    .theme
                    .as_ref()
                    .unwrap()
                    .lay_out(width, height)
                    .layer(&"copyright".into())
                    .is_some_and(|layer| !layer.hidden);
                assert_eq!(copyright, footer != Some(false), "{case}: the footer");
                let backdrop = slide.backdrop.as_ref().unwrap().theme.as_ref().unwrap();
                let lowest = &backdrop.lay_out(width, height).layers[0];
                if kind == "video" {
                    assert!(
                        matches!(&lowest.content, LayerContent::Video(media)
                            if media.asset.as_ref().map(opal_model::AssetRef::as_str) == Some(video)),
                        "{case}: the video is the background, not {lowest:?}"
                    );
                    continue;
                }
                let image = renderer.render_slide(slide, width, height).unwrap();
                save(&format!("footer-toggle-{kind}"), &image);
                let [r, g, b, _] = pixel(&image, 4, 4);
                assert!(
                    r < 30 && g > 170 && b < 30,
                    "{case}: the background is the green {kind}, not {r} {g} {b}"
                );
            }
        }
    }
}

/// The words' gold pixels: how many, and the box they fill (left, top,
/// right, bottom).
fn gold_box(image: &RgbaImage) -> (usize, [u32; 4]) {
    let mut count = 0;
    let mut bounds = [u32::MAX, u32::MAX, 0, 0];
    for y in 0..image.height {
        for x in 0..image.width {
            let [r, g, b, _] = pixel(image, x, y);
            if r > 200 && (150..235).contains(&g) && b < 160 {
                count += 1;
                bounds = [
                    bounds[0].min(x),
                    bounds[1].min(y),
                    bounds[2].max(x),
                    bounds[3].max(y),
                ];
            }
        }
    }
    (count, bounds)
}

/// The theme's text style options, each drawn at several screen shapes
/// against the same words without it: weight, letter and line spacing,
/// capitals, lines and position.
#[test]
#[allow(clippy::too_many_lines, reason = "one check per option")]
fn text_style_options_draw_as_set() {
    use opal_model::theme::edit;
    use serde_json::{Value, json};

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let song = example("amazing-grace.opal");
    let mut draw = |format: Value, width: u32, height: u32, name: &str| {
        let mut theme = words_only_starter();
        let content = edit::content_mut(&mut theme).unwrap();
        let mut format = format;
        format["color"] = json!("#FFD36E");
        format["shadow"] = json!({"color": "#00000000"});
        format["weight"] = format.get("weight").cloned().unwrap_or(json!(400));
        edit::change_layer(content, "lyrics", &json!({ "format": format })).unwrap();
        let spec = starter(&theme);
        let slides = renderer.text(|text| deck(text, &spec, &song, (width, height)));
        let image = renderer.render_slide(&slides[0], width, height).unwrap();
        save(&format!("text-style-{name}"), &image);
        gold_box(&image)
    };
    for (aspect, width, height) in [("16x9", 640, 360), ("4x3", 480, 360), ("9x16", 360, 640)] {
        let (plain, plain_box) = draw(json!({}), width, height, &format!("plain-{aspect}"));
        assert!(plain > 200, "{aspect}: the words are missing");
        let wide = |b: [u32; 4]| b[2] - b[0];
        let tall = |b: [u32; 4]| b[3] - b[1];

        let (bold, _) = draw(
            json!({"weight": 700}),
            width,
            height,
            &format!("bold-{aspect}"),
        );
        assert!(
            bold > plain,
            "{aspect}: bold ({bold}) isn't heavier than {plain}"
        );

        let (_, spaced) = draw(
            json!({"letterSpacing": 0.2}),
            width,
            height,
            &format!("spaced-{aspect}"),
        );
        assert!(
            wide(spaced) > wide(plain_box) || tall(spaced) > tall(plain_box),
            "{aspect}: letter spacing doesn't widen the words"
        );

        // Wider line spacing leaves more empty rows between the lines (a
        // tall screen may move a line to the next slide instead).
        let (airy_count, airy) = draw(
            json!({"lineHeight": 2.0}),
            width,
            height,
            &format!("lines-{aspect}"),
        );
        let ink = |count: usize, b: [u32; 4]| {
            f64::from(u32::try_from(count).unwrap_or(u32::MAX)) / f64::from(tall(b).max(1))
        };
        assert!(
            ink(airy_count, airy) < ink(plain, plain_box),
            "{aspect}: line spacing doesn't spread the lines"
        );

        let (capitals, capitals_box) = draw(
            json!({"caps": "all"}),
            width,
            height,
            &format!("caps-{aspect}"),
        );
        assert!(
            capitals > plain,
            "{aspect}: all caps draws no larger letters"
        );
        // Small capitals (scaled, as the bundled font has no `smcp`):
        // smaller than capitals, and not the words as typed.
        let (small, small_box) = draw(
            json!({"caps": "small"}),
            width,
            height,
            &format!("small-caps-{aspect}"),
        );
        assert!(
            small != plain && small < capitals && tall(small_box) < tall(capitals_box),
            "{aspect}: small caps ({small}, {small_box:?}) against all caps ({capitals}, {capitals_box:?})"
        );

        let (underlined, _) = draw(
            json!({"underline": true}),
            width,
            height,
            &format!("underline-{aspect}"),
        );
        assert!(underlined > plain, "{aspect}: no underline drawn");
        let (struck, _) = draw(
            json!({"strikethrough": true}),
            width,
            height,
            &format!("strike-{aspect}"),
        );
        assert!(struck > plain, "{aspect}: no strike drawn");

        for position in ["super", "sub"] {
            let (count, _) = draw(
                json!({"position": position}),
                width,
                height,
                &format!("{position}-{aspect}"),
            );
            assert!(
                count < plain,
                "{aspect}: {position}script ({count}) isn't smaller than {plain}"
            );
        }
    }
}

/// A custom slide's words placed by hand (as fractions of the slide) draw
/// inside that box at every screen shape.
#[test]
fn boxes_placed_on_a_custom_slide_draw_where_they_were_put() {
    use opal_model::theme::item_edit::{Scope, change_overrides};
    use opal_model::theme::placement::Placed;
    use serde_json::json;

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let file = json!({
        "format": "opal-item", "version": 1,
        "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7f21", "kind": "slides",
        "title": "Notices", "core": {}, "metadata": {},
        "content": {"sections": [
            {"id": "notices", "type": "other", "slides": [["Amber river"]]}
        ]}
    });
    let mut item = Item::from_slice(&serde_json::to_vec(&file).unwrap())
        .unwrap()
        .item;
    let words = Placed::new(0.55, 0.6, 0.4, 0.3);
    change_overrides(
        &mut item,
        &Scope::Slide {
            section: "notices".into(),
            index: 0,
        },
        &json!({"layers": {"lyrics": {
            "frame": words.frame()["frame"],
            "format": {"color": "#FFD36E", "shadow": {"color": "#00000000"}}
        }}}),
    )
    .unwrap();
    let spec = starter(&opal_model::theme::default_starter());
    for (aspect, width, height) in [("16x9", 640, 360), ("4x3", 480, 360), ("9x16", 360, 640)] {
        let slides = renderer.text(|text| deck(text, &spec, &item, (width, height)));
        let image = renderer.render_slide(&slides[0], width, height).unwrap();
        save(&format!("placed-box-{aspect}"), &image);
        let (count, [left, top, right, bottom]) = gold_box(&image);
        assert!(count > 50, "{aspect}: the words are missing");
        let (w, h) = (f64::from(width), f64::from(height));
        // A pixel of slack for smoothing at the edges.
        let inside = |v: u32, from: f64, to: f64, of: f64| {
            f64::from(v) >= from.mul_add(of, -1.0) && f64::from(v) <= to.mul_add(of, 1.0)
        };
        assert!(
            inside(left, words.x, words.right(), w)
                && inside(right, words.x, words.right(), w)
                && inside(top, words.y, words.bottom(), h)
                && inside(bottom, words.y, words.bottom(), h),
            "{aspect}: the words ({left}, {top}) to ({right}, {bottom}) are outside {words:?}"
        );
    }
}

/// A song whose every line uses one named text style with `marks`, from
/// the snapshot the song keeps of it (the library has no styles here).
fn styled_song(marks: &serde_json::Value) -> Item {
    use serde_json::{Value, json};

    const STYLE: &str = "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11";
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/examples/amazing-grace.opal");
    let mut file: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    // The words without their chords, as runs in the style.
    let run = |line: &str| {
        let mut text = String::new();
        let mut in_chord = false;
        for c in line.chars() {
            match c {
                '[' => in_chord = true,
                ']' => in_chord = false,
                _ if !in_chord => text.push(c),
                _ => {}
            }
        }
        json!([{"text": text, "style": STYLE}])
    };
    for section in file["content"]["sections"].as_array_mut().unwrap() {
        for slide in section["slides"].as_array_mut().unwrap() {
            for line in slide.as_array_mut().unwrap() {
                if let Some(text) = line.as_str() {
                    *line = run(text);
                }
            }
        }
    }
    let mut fallback = marks.clone();
    fallback["name"] = json!("Test");
    file["styleFallbacks"] = json!({ STYLE: fallback });
    Item::from_slice(&serde_json::to_vec(&file).unwrap())
        .unwrap()
        .item
}

/// A named text style's options draw on the words that use it, as the
/// theme's own do, at several screen shapes: the font's weight, letter and
/// line spacing, capitals, lines and position.
#[test]
#[allow(clippy::too_many_lines, reason = "one check per option")]
fn a_text_style_draws_its_options_as_set() {
    use opal_model::theme::edit;
    use serde_json::{Value, json};

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let mut theme = words_only_starter();
    let content = edit::content_mut(&mut theme).unwrap();
    edit::change_layer(
        content,
        "lyrics",
        &json!({"format": {"color": "#FFD36E", "shadow": {"color": "#00000000"}, "weight": 400}}),
    )
    .unwrap();
    let spec = starter(&theme);
    let mut draw = |marks: Value, width: u32, height: u32, name: &str| {
        let song = styled_song(&marks);
        let slides = renderer.text(|text| deck(text, &spec, &song, (width, height)));
        let image = renderer.render_slide(&slides[0], width, height).unwrap();
        save(&format!("style-{name}"), &image);
        gold_box(&image)
    };
    for (aspect, width, height) in [("16x9", 640, 360), ("4x3", 480, 360), ("9x16", 360, 640)] {
        let (plain, plain_box) = draw(json!({}), width, height, &format!("plain-{aspect}"));
        assert!(plain > 200, "{aspect}: the words are missing");
        let wide = |b: [u32; 4]| b[2] - b[0];
        let tall = |b: [u32; 4]| b[3] - b[1];
        let ink = |count: usize, b: [u32; 4]| {
            f64::from(u32::try_from(count).unwrap_or(u32::MAX)) / f64::from(tall(b).max(1))
        };

        let (heavy, _) = draw(
            json!({"weight": 800}),
            width,
            height,
            &format!("weight-{aspect}"),
        );
        assert!(
            heavy > plain,
            "{aspect}: weight 800 ({heavy}) isn't heavier than {plain}"
        );

        let (_, spaced) = draw(
            json!({"letterSpacing": 0.2}),
            width,
            height,
            &format!("spaced-{aspect}"),
        );
        assert!(
            wide(spaced) > wide(plain_box) || tall(spaced) > tall(plain_box),
            "{aspect}: the style's letter spacing doesn't widen the words"
        );

        let (airy_count, airy) = draw(
            json!({"lineHeight": 2.0}),
            width,
            height,
            &format!("lines-{aspect}"),
        );
        assert!(
            ink(airy_count, airy) < ink(plain, plain_box),
            "{aspect}: the style's line spacing doesn't spread the lines"
        );

        let (capitals, capitals_box) = draw(
            json!({"caps": "all"}),
            width,
            height,
            &format!("caps-{aspect}"),
        );
        assert!(
            capitals > plain,
            "{aspect}: all caps draws no larger letters"
        );
        let (small, small_box) = draw(
            json!({"caps": "small"}),
            width,
            height,
            &format!("small-caps-{aspect}"),
        );
        assert!(
            small != plain && small < capitals && tall(small_box) < tall(capitals_box),
            "{aspect}: small caps ({small}, {small_box:?}) against all caps ({capitals}, {capitals_box:?})"
        );

        for (mark, what) in [("u", "underline"), ("s", "strike")] {
            let (count, _) = draw(
                json!({ mark: true }),
                width,
                height,
                &format!("{what}-{aspect}"),
            );
            assert!(count > plain, "{aspect}: no {what} drawn");
        }
        for mark in ["sup", "sub"] {
            let (count, _) = draw(
                json!({ mark: true }),
                width,
                height,
                &format!("{mark}-{aspect}"),
            );
            assert!(
                count < plain,
                "{aspect}: {mark} ({count}) isn't smaller than {plain}"
            );
        }
    }
}

#[test]
fn animated_gradient_moves_and_loops_seamlessly() {
    use opal_model::theme::edit::{self, Background, BackgroundKind};
    use opal_model::theme::{GradientAnimation, GradientMotion};

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let song = example("amazing-grace.opal");

    for effect in [
        GradientMotion::Wave,
        GradientMotion::Flow,
        GradientMotion::Swirl,
        GradientMotion::Pulse,
    ] {
        let mut theme = words_only_starter();
        let mut gradient = edit::starting_gradient("#FF5772");
        gradient.stops[1].color = "#2E0EC7".into();
        gradient.animation = Some(GradientAnimation {
            effect: effect.clone(),
            duration: Some(8.0),
            extra: opal_model::Extra::new(),
        });
        let mut background = Background::new(BackgroundKind::Gradient);
        background.gradient = Some(gradient);
        edit::set_background(&mut theme, background).unwrap();

        let spec = starter(&theme);
        let slides = renderer.text(|text| deck(text, &spec, &song, (320, 180)));
        assert!(slides[0].animated_gradient.is_some());
        assert!(slides[0].backdrop.is_none());
        assert!(
            slides[0]
                .background_only()
                .is_some_and(|bg| bg.animated_gradient.is_some())
        );

        let t0 = renderer.render_slide_at(&slides[0], 0.0, 320, 180).unwrap();
        let t_mid = renderer.render_slide_at(&slides[0], 3.0, 320, 180).unwrap();
        let t_loop = renderer.render_slide_at(&slides[0], 8.0, 320, 180).unwrap();

        let diff_mid = t0
            .pixels
            .iter()
            .zip(&t_mid.pixels)
            .filter(|(a, b)| a.abs_diff(**b) > 4)
            .count();
        assert!(
            diff_mid > 1_000,
            "{effect:?}: expected animated gradient to change over time, diff={diff_mid}"
        );

        let max_loop_diff = t0
            .pixels
            .iter()
            .zip(&t_loop.pixels)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        assert!(
            max_loop_diff <= 2,
            "{effect:?}: expected seamless loop at t=duration, max channel diff={max_loop_diff}"
        );
    }
}

#[test]
fn noise_filter_adds_grain_to_static_and_animated_backgrounds() {
    use opal_model::theme::edit::{self, Background, BackgroundKind};
    use opal_model::theme::{GradientAnimation, GradientMotion};
    use serde_json::json;

    let Some(renderer) = renderer() else { return };
    let mut renderer = renderer.lock().unwrap();
    let song = example("amazing-grace.opal");

    for animated in [false, true] {
        let mut theme = words_only_starter();
        let mut gradient = edit::starting_gradient("#335577");
        gradient.stops[1].color = "#335577".into();
        if animated {
            gradient.animation = Some(GradientAnimation {
                effect: GradientMotion::Wave,
                duration: Some(10.0),
                extra: opal_model::Extra::new(),
            });
        }
        let mut background = Background::new(BackgroundKind::Gradient);
        background.gradient = Some(gradient);
        edit::set_background(&mut theme, background).unwrap();

        let spec_clean = starter(&theme);
        let slides_clean = renderer.text(|text| deck(text, &spec_clean, &song, (160, 90)));
        let clean = renderer.render_slide(&slides_clean[0], 160, 90).unwrap();

        let content = edit::content_mut(&mut theme).unwrap();
        let layer_id = content.layers[0].id.as_str().to_owned();
        edit::change_layer(
            content,
            &layer_id,
            &json!({"filters": [{"type": "noise", "amount": 0.6}]}),
        )
        .unwrap();

        let spec_noisy = starter(&theme);
        let slides_noisy = renderer.text(|text| deck(text, &spec_noisy, &song, (160, 90)));
        let noisy = renderer.render_slide(&slides_noisy[0], 160, 90).unwrap();

        let changed = clean
            .pixels
            .iter()
            .zip(&noisy.pixels)
            .filter(|(a, b)| a.abs_diff(**b) > 4)
            .count();
        assert!(
            changed > 1_000,
            "animated={animated}: expected noise filter to add visible grain, changed={changed}"
        );
    }
}
