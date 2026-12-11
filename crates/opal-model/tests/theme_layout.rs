//! Laying out themes: proportions across resolutions and aspect ratios,
//! anchors, per-aspect layouts, masters and items' changes. No golden
//! files: every expectation is worked out from the theme's numbers.

use crate::support;

use opal_model::theme::layout::{LayerContent, ResolvedPaint};
use opal_model::theme::{
    Canvas, Level, Rect, ResolvedLayer, ResolvedTheme, SafeArea, Size, Target, Theme, ThemeContent,
    lay_out,
};
use opal_model::{Item, Kind, SectionId};

fn example(name: &str) -> Item {
    let path = support::repo().join("schemas/examples").join(name);
    Item::from_slice(&std::fs::read(path).unwrap())
        .unwrap()
        .item
}

fn theme(item: &Item) -> Theme<'_> {
    Theme::from_item(item).expect("a theme")
}

const EPSILON: f64 = 1e-9;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < EPSILON * a.abs().max(b.abs()).max(1.0)
}

fn assert_rect(actual: Rect, expected: Rect) {
    assert!(
        close(actual.x, expected.x)
            && close(actual.y, expected.y)
            && close(actual.width, expected.width)
            && close(actual.height, expected.height),
        "{actual:?} is not {expected:?}"
    );
}

fn layer<'a>(resolved: &'a ResolvedTheme, id: &str) -> &'a ResolvedLayer {
    resolved
        .layer(&id.into())
        .unwrap_or_else(|| panic!("no layer {id}"))
}

fn text_size(layer: &ResolvedLayer) -> f64 {
    match &layer.content {
        LayerContent::Text(text) => text.format.size,
        other => panic!("{} is not text: {other:?}", layer.id),
    }
}

/// Every layer, depth first.
fn flatten(layers: &[ResolvedLayer]) -> Vec<&ResolvedLayer> {
    layers
        .iter()
        .flat_map(|l| std::iter::once(l).chain(flatten(&l.children)))
        .collect()
}

/// The shapes and resolutions the layout must keep in proportion: 4:3,
/// 16:9, 16:10, 32:9 and 9:16, each at 720p and 4K (2160p).
const SHAPES: [(&str, f64, f64); 5] = [
    ("4:3", 4.0, 3.0),
    ("16:9", 16.0, 9.0),
    ("16:10", 16.0, 10.0),
    ("32:9", 32.0, 9.0),
    ("9:16", 9.0, 16.0),
];

/// A canvas of `shape` whose shorter side is `lines` pixels.
fn canvas(w: f64, h: f64, lines: f64) -> Canvas {
    let scale = lines / w.min(h);
    Canvas::new(w * scale, h * scale)
}

fn themes() -> Vec<(String, Item)> {
    ["opal-dark.opal", "opal-light.opal", "lower-third.opal"]
        .into_iter()
        .map(|name| (name.to_owned(), example(name)))
        .collect()
}

#[test]
fn proportions_are_the_same_at_720p_and_4k() {
    let song = example("amazing-grace.opal");
    for (name, item) in themes() {
        for safe in [SafeArea::NONE, SafeArea::TITLE] {
            for (shape, w, h) in SHAPES {
                let small = canvas(w, h, 720.0).with_safe_area(safe);
                let large = canvas(w, h, 2160.0).with_safe_area(safe);
                let target = Target::item(&song);
                let a = lay_out(theme(&item), &target, &small);
                let b = lay_out(theme(&item), &target, &large);
                let (la, lb) = (flatten(&a.layers), flatten(&b.layers));
                assert_eq!(la.len(), lb.len());
                for (x, y) in la.iter().zip(&lb) {
                    assert_eq!(x.id, y.id);
                    let (rx, ry) = (x.rect.relative_to(a.canvas), y.rect.relative_to(b.canvas));
                    assert_rect(rx, ry);
                    if let (LayerContent::Text(tx), LayerContent::Text(ty)) =
                        (&x.content, &y.content)
                    {
                        assert!(
                            close(
                                tx.format.size / a.canvas.height,
                                ty.format.size / b.canvas.height
                            ),
                            "{name} {shape} {}: font sizes out of proportion",
                            x.id
                        );
                        assert!(close(
                            tx.fitting.min / a.canvas.height,
                            ty.fitting.min / b.canvas.height
                        ));
                    }
                    if let (LayerContent::Shape(sx), LayerContent::Shape(sy)) =
                        (&x.content, &y.content)
                    {
                        assert!(close(
                            sx.radius / a.canvas.height,
                            sy.radius / b.canvas.height
                        ));
                    }
                    for (fx, fy) in x.filters.iter().zip(&y.filters) {
                        assert!(close(
                            fx.radius / a.canvas.height,
                            fy.radius / b.canvas.height
                        ));
                    }
                }
            }
        }
    }
}

#[test]
fn layers_stay_inside_their_area_on_every_shape() {
    let song = example("amazing-grace.opal");
    for (name, item) in themes() {
        for (shape, w, h) in SHAPES {
            let c = canvas(w, h, 1080.0).with_safe_area(SafeArea::TITLE);
            let resolved = lay_out(theme(&item), &Target::item(&song), &c);
            let full = Rect::of_size(resolved.canvas);
            for l in flatten(&resolved.layers) {
                assert!(
                    full.contains_rect(l.rect, 1e-6),
                    "{name} {shape} {}: {:?}",
                    l.id,
                    l.rect
                );
                let safe_frame = l
                    .props
                    .frame
                    .as_ref()
                    .is_some_and(|f| f.area == Some(opal_model::theme::Area::Safe));
                if safe_frame
                    && !resolved
                        .layers
                        .iter()
                        .any(|top| top.children.iter().any(|c| c.id == l.id))
                {
                    assert!(
                        resolved.safe.contains_rect(l.rect, 1e-6),
                        "{name} {shape} {} leaves the safe area",
                        l.id
                    );
                }
            }
        }
    }
}

#[test]
fn anchors_margins_and_maximums() {
    let dark = example("opal-dark.opal");
    let song = example("amazing-grace.opal");
    let target = Target::item(&song);

    // 16:9, no safe area: the lyrics are 90% wide (exactly the 1.6 × height
    // maximum), anchored to the top with a 6% margin.
    let r = lay_out(theme(&dark), &target, &Canvas::new(1920.0, 1080.0));
    assert_rect(
        layer(&r, "lyrics").rect,
        Rect::new(96.0, 64.8, 1728.0, 712.8),
    );
    // The second language keeps to the bottom, 5% up.
    assert_rect(
        layer(&r, "secondary").rect,
        Rect::new(96.0, 1080.0 - 54.0 - 216.0, 1728.0, 216.0),
    );
    // The background has no frame, so it covers the canvas.
    assert_rect(
        layer(&r, "background").rect,
        Rect::new(0.0, 0.0, 1920.0, 1080.0),
    );

    // 32:9: 90% of the width would be 3456 px; the maximum keeps the lyrics
    // to 1.6 × the height, centred.
    let wide = lay_out(theme(&dark), &target, &Canvas::new(3840.0, 1080.0));
    assert_rect(
        layer(&wide, "lyrics").rect,
        Rect::new(1056.0, 64.8, 1728.0, 712.8),
    );

    // With a title-safe area, the box is placed inside it.
    let safe = lay_out(
        theme(&dark),
        &target,
        &Canvas::new(1920.0, 1080.0).with_safe_area(SafeArea::TITLE),
    );
    assert_rect(safe.safe, Rect::new(96.0, 54.0, 1728.0, 972.0));
    assert_rect(
        layer(&safe, "lyrics").rect,
        Rect::new(
            96.0 + (1728.0 - 1555.2) / 2.0,
            54.0 + 0.06 * 972.0,
            1555.2,
            0.66 * 972.0,
        ),
    );

    // Font sizes are fractions of the canvas height.
    assert!(close(text_size(layer(&r, "lyrics")), 0.075 * 1080.0));
    assert!(close(text_size(layer(&r, "secondary")), 0.05 * 1080.0));
}

#[test]
fn fixed_aspect_logos_and_gradients() {
    let light = example("opal-light.opal");
    let r = lay_out(
        theme(&light),
        &Target::theme_only(),
        &Canvas::new(1920.0, 1080.0).with_safe_area(SafeArea::TITLE),
    );
    // A square 12% of the height, in the safe area's top-right corner.
    let side = 0.12 * 1080.0;
    assert_rect(
        layer(&r, "logo").rect,
        Rect::new(96.0 + 1728.0 - side, 54.0, side, side),
    );
    // The band runs along the bottom, its gradient left to right.
    let band = layer(&r, "band");
    assert_rect(band.rect, Rect::new(0.0, 1080.0 - 86.4, 1920.0, 86.4));
    let LayerContent::Shape(shape) = &band.content else {
        panic!("not a shape")
    };
    let Some(ResolvedPaint::Linear { start, end, stops }) = &shape.fill else {
        panic!("not a linear gradient: {:?}", shape.fill)
    };
    assert!(close(start.x, 0.0) && close(end.x, 1920.0));
    assert!(close(start.y, end.y));
    assert_eq!(stops.len(), 2);
}

#[test]
fn groups_lay_out_their_children_in_their_box() {
    let lower = example("lower-third.opal");
    let song = example("amazing-grace.opal");
    let r = lay_out(
        theme(&lower),
        &Target::item(&song),
        &Canvas::new(1920.0, 1080.0).with_safe_area(SafeArea::ACTION),
    );
    let band = layer(&r, "band");
    assert_eq!(band.children.len(), 2);
    let bar = layer(&r, "bar");
    assert_rect(bar.rect, band.rect);
    let lyrics = layer(&r, "lyrics");
    let (mx, my) = (0.03 * 1080.0, 0.015 * 1080.0);
    assert_rect(
        lyrics.rect,
        Rect::new(
            band.rect.x + mx,
            band.rect.y + my,
            band.rect.width - 2.0 * mx,
            band.rect.height - 2.0 * my,
        ),
    );
    // The band keeps to the bottom of the safe area.
    assert!(close(
        band.rect.bottom(),
        r.safe.bottom() - 0.02 * r.safe.height
    ));
    // The canvas is transparent, for keying over video.
    assert_eq!(r.background.a, 0);
}

#[test]
fn masters_are_chosen_by_kind_and_by_items() {
    let dark = example("opal-dark.opal");
    let song = example("amazing-grace.opal");
    let c = Canvas::new(1920.0, 1080.0);
    let r = lay_out(theme(&dark), &Target::item(&song), &c);
    let master = r.master.as_ref().unwrap();
    assert_eq!(
        (master.id.as_str(), &master.source),
        ("lyrics", &Level::Theme)
    );
    // Shared layers come first, then the master's.
    let ids: Vec<_> = r.layers.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(ids, ["background", "lyrics", "secondary"]);

    // A kind no master lists gets the first master.
    let style = example("emphasis.opal");
    let r = lay_out(theme(&dark), &Target::item(&style), &c);
    assert_eq!(r.master.unwrap().id.as_str(), "lyrics");

    // An item that asks for the blank master gets its change to the shared
    // background and its transition.
    let mut blank = song.clone();
    let overrides = &mut blank.theme.get_or_insert_with(Default::default).overrides;
    overrides.master = Some("blank".into());
    let r = lay_out(theme(&dark), &Target::item(&blank), &c);
    assert_eq!(r.master.as_ref().unwrap().source, Level::Item);
    let background = layer(&r, "background");
    assert_eq!(background.sources.level("filters"), Level::Master);
    assert!(close(background.filters[0].amount, 0.4));
    assert_eq!(r.transition.source, Level::Master);
    assert!(close(r.transition.duration, 1.0));
    assert_eq!(r.layers.len(), 1);

    // A master the theme does not have is ignored.
    let mut missing = song;
    missing
        .theme
        .get_or_insert_with(Default::default)
        .overrides
        .master = Some("nope".into());
    let r = lay_out(theme(&dark), &Target::item(&missing), &c);
    assert_eq!(r.master.unwrap().id.as_str(), "lyrics");
}

#[test]
fn item_section_and_slide_changes_merge_in_order() {
    let light = example("opal-light.opal");
    let welcome = example("welcome.opal");
    let c = Canvas::new(1920.0, 1080.0);
    let wifi = SectionId::from("wifi");
    let notices = SectionId::from("notices");

    // Item level: the lyrics are heavier everywhere.
    let r = lay_out(
        theme(&light),
        &Target::item(&welcome).slide(&notices, 0),
        &c,
    );
    let lyrics = layer(&r, "lyrics");
    assert_eq!(lyrics.sources.level("format.weight"), Level::Item);
    assert_eq!(lyrics.props.format.as_ref().unwrap().weight, Some(600.0));
    assert!(!layer(&r, "logo").hidden);
    assert_eq!(r.transition.source, Level::Theme);

    // The Wi-Fi section hides the logo; its first slide changes the size and
    // colour of the lyrics (keeping the item's weight and the theme's
    // font) and cuts straight to it.
    let r = lay_out(theme(&light), &Target::item(&welcome).slide(&wifi, 0), &c);
    assert!(layer(&r, "logo").hidden);
    assert_eq!(
        layer(&r, "logo").sources.level("hidden"),
        Level::Section(wifi.clone())
    );
    let lyrics = layer(&r, "lyrics");
    let slide = Level::Slide {
        section: wifi.clone(),
        index: 0,
    };
    assert_eq!(lyrics.sources.level("format.size"), slide);
    assert_eq!(lyrics.sources.level("format.color"), slide);
    assert_eq!(lyrics.sources.level("format.weight"), Level::Item);
    assert_eq!(lyrics.sources.level("format.font"), Level::Theme);
    assert!(close(text_size(lyrics), 0.06 * 1080.0));
    assert_eq!(r.transition.source, slide);
    assert!(close(r.transition.duration, 0.0));
    assert_eq!(r.visible().count(), 3);

    // Other slides of the section only get the section's changes.
    let r = lay_out(theme(&light), &Target::item(&welcome).slide(&wifi, 1), &c);
    assert_eq!(
        layer(&r, "lyrics").sources.level("format.size"),
        Level::Layer
    );
}

#[test]
fn themes_without_masters_and_the_basic_theme() {
    let basic = ThemeContent::basic();
    let r = lay_out(
        Theme::unsaved("Basic", &basic),
        &Target::theme_only(),
        &Canvas::new(1280.0, 720.0),
    );
    assert!(r.master.is_none());
    assert!(
        r.placeholder(&opal_model::theme::Placeholder::Lyrics)
            .is_some()
    );
    assert!(
        r.placeholder(&opal_model::theme::Placeholder::Secondary)
            .is_some()
    );
    let lyrics = layer(&r, "lyrics");
    assert_eq!(lyrics.sources.level("format.weight"), Level::Theme);
    let LayerContent::Text(text) = &lyrics.content else {
        panic!()
    };
    assert!(text.format.outline.is_some() && text.format.shadow.is_some());
    assert!(close(text.format.size, 0.075 * 720.0));
}

#[test]
fn the_resolved_kind_of_media_layers() {
    let dark = example("opal-dark.opal");
    let r = lay_out(
        theme(&dark),
        &Target::theme_only(),
        &Canvas::new(1920.0, 1080.0),
    );
    let background = layer(&r, "background");
    let LayerContent::Video(video) = &background.content else {
        panic!("not a video")
    };
    assert!(video.looped && video.muted);
    // A square video behind a 16:9 canvas is cropped around its focal
    // point, which is above the middle.
    let placement = video.placement(background.rect, Size::new(1080.0, 1080.0));
    assert_rect(placement.dest, background.rect);
    assert!(close(placement.source.width, 1080.0));
    assert!(close(placement.source.height, 607.5));
    assert!(close(placement.source.y, 0.35 * 1080.0 - 607.5 / 2.0));
    assert_eq!(Kind::Theme, theme_kind(&dark));
}

fn theme_kind(item: &Item) -> Kind {
    item.kind()
}
