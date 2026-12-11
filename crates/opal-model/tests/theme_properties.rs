//! Property tests for themes: layout scales with the canvas, cropping
//! keeps the focal point, safe areas stay on the canvas, axes stay in their
//! area, the nearest aspect layout is chosen, and any theme round-trips
//! through its canonical form and matches the schema.

use crate::support;

use std::sync::OnceLock;

use opal_model::theme::layout::place_axis;
use opal_model::theme::media::cover_crop;
use opal_model::theme::{
    Anchor, Area, Axis, Blend, Canvas, Filter, FilterType, FitMode, Fitting, Focus, Frame, Layer,
    LayerPatch, LayerProps, LayerType, Length, LengthTerms, Master, Paint, Placeholder, Rect,
    SafeArea, Size, Target, TextFormat, Theme, ThemeContent, lay_out,
};
use opal_model::{Body, Extra, Item, ItemId};
use proptest::collection::{btree_map, vec};
use proptest::option;
use proptest::prelude::*;

fn example(name: &str) -> Item {
    let path = support::repo().join("schemas/examples").join(name);
    Item::from_slice(&std::fs::read(path).unwrap())
        .unwrap()
        .item
}

fn examples() -> &'static [Item] {
    static EXAMPLES: OnceLock<Vec<Item>> = OnceLock::new();
    EXAMPLES.get_or_init(|| {
        ["opal-dark.opal", "opal-light.opal", "lower-third.opal"]
            .map(example)
            .into()
    })
}

fn schemas() -> &'static support::Schemas {
    static SCHEMAS: OnceLock<support::Schemas> = OnceLock::new();
    SCHEMAS.get_or_init(support::Schemas::load)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn flat(layers: &[opal_model::theme::ResolvedLayer]) -> Vec<Rect> {
    layers
        .iter()
        .flat_map(|l| std::iter::once(l.rect).chain(flat(&l.children)))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn layout_scales_with_the_canvas(
        which in 0..3_usize,
        width in 100.0..8000.0_f64,
        height in 100.0..8000.0_f64,
        scale in 0.25..8.0_f64,
        inset in 0.0..0.2_f64,
    ) {
        let item = &examples()[which];
        let theme = Theme::from_item(item).unwrap();
        let safe = SafeArea::uniform(inset);
        let a = lay_out(theme, &Target::theme_only(), &Canvas::new(width, height).with_safe_area(safe));
        let b = lay_out(theme, &Target::theme_only(), &Canvas::new(width * scale, height * scale).with_safe_area(safe));
        for (x, y) in flat(&a.layers).into_iter().zip(flat(&b.layers)) {
            prop_assert!(close(x.x * scale, y.x) && close(x.y * scale, y.y), "{x:?} {y:?}");
            prop_assert!(close(x.width * scale, y.width) && close(x.height * scale, y.height));
        }
    }

    #[test]
    fn cover_crops_keep_the_focal_point(
        width in 1.0..10000.0_f64,
        height in 1.0..10000.0_f64,
        target in 0.1..10.0_f64,
        fx in 0.0..=1.0_f64,
        fy in 0.0..=1.0_f64,
    ) {
        let source = Size::new(width, height);
        let focus = Focus { x: Some(fx), y: Some(fy), extra: Extra::new() };
        let crop = cover_crop(source, target, &focus);
        prop_assert!(Rect::of_size(source).contains_rect(crop, 1e-6 * width.max(height)));
        prop_assert!(close(crop.width / crop.height, target) || crop.width.min(crop.height) < 1e-9);
        // As large as the source allows on one side.
        prop_assert!(close(crop.width, width) || close(crop.height, height));
        let (px, py) = (fx * width, fy * height);
        let tolerance = 1e-6 * width.max(height);
        prop_assert!(crop.x - tolerance <= px && px <= crop.right() + tolerance);
        prop_assert!(crop.y - tolerance <= py && py <= crop.bottom() + tolerance);
    }

    #[test]
    fn safe_areas_stay_on_the_canvas(
        width in 1.0..8000.0_f64,
        height in 1.0..8000.0_f64,
        insets in vec(-0.5..1.5_f64, 4),
    ) {
        let canvas = Size::new(width, height);
        let safe = SafeArea { top: insets[0], right: insets[1], bottom: insets[2], left: insets[3] };
        let rect = safe.rect(canvas);
        prop_assert!(rect.width >= 0.0 && rect.height >= 0.0);
        prop_assert!(Rect::of_size(canvas).contains_rect(rect, 1e-6 * width.max(height)));
        // Insets within range are taken exactly.
        if insets.iter().all(|i| (0.0..=0.5).contains(i)) {
            prop_assert!(close(rect.x, insets[3] * width));
            prop_assert!(close(rect.bottom(), (1.0 - insets[2]) * height));
        }
    }

    #[test]
    fn boxes_keep_to_their_anchor(
        origin in -1000.0..1000.0_f64,
        length in 0.0..5000.0_f64,
        start in 0.0..0.5_f64,
        end in 0.0..0.5_f64,
        size in 0.0..1.0_f64,
        anchor in prop::sample::select(vec![Anchor::Start, Anchor::Centre, Anchor::End, Anchor::Stretch]),
    ) {
        let axis = Axis {
            anchor: Some(anchor.clone()),
            start: Some(Length::Fraction(start)),
            end: Some(Length::Fraction(end)),
            size: Some(Length::Fraction(size)),
            ..Axis::default()
        };
        let canvas = Size::new(1920.0, 1080.0);
        let (position, got) = place_axis(Some(&axis), origin, length, canvas);
        let available = (length * (1.0 - start - end)).max(0.0);
        let from = origin + start * length;
        let tolerance = 1e-9 * length.max(1.0) + 1e-9 * origin.abs();
        if anchor == Anchor::Stretch {
            prop_assert!(close(got, available) && (position - from).abs() <= tolerance);
        } else {
            prop_assert!(close(got, size * length));
            if got <= available {
                prop_assert!(position >= from - tolerance && position + got <= from + available + tolerance);
            }
            match anchor {
                Anchor::Start => prop_assert!((position - from).abs() <= tolerance),
                Anchor::End => prop_assert!((position + got - from - available).abs() <= tolerance),
                _ => prop_assert!((position + got / 2.0 - from - available / 2.0).abs() <= tolerance),
            }
        }
    }

    #[test]
    fn themes_round_trip_and_match_the_schema(item in theme_item()) {
        let text = item.to_canonical_string();
        let loaded = Item::from_slice(text.as_bytes()).unwrap();
        prop_assert_eq!(&loaded.item, &item);
        prop_assert_eq!(loaded.item.to_canonical_string(), text.clone());
        if let Err(error) = schemas().check_item(&text) {
            return Err(TestCaseError::fail(format!("{error}\n{text}")));
        }
        // Whatever the theme, layout gives finite boxes on the canvas.
        let theme = Theme::from_item(&loaded.item).unwrap();
        let resolved = lay_out(theme, &Target::theme_only(), &Canvas::new(1280.0, 720.0));
        for rect in flat(&resolved.layers) {
            prop_assert!(rect.x.is_finite() && rect.y.is_finite() && rect.width >= 0.0 && rect.height >= 0.0);
        }
    }
}

fn extra() -> impl Strategy<Value = Extra> {
    btree_map("x-[a-z]{1,4}", any::<i32>(), 0..2)
        .prop_map(|m| m.into_iter().map(|(k, v)| (k, v.into())).collect())
}

fn length() -> impl Strategy<Value = Length> {
    prop_oneof![
        (0.0..1.0_f64).prop_map(Length::Fraction),
        (option::of(0.0..1.0_f64), option::of(0.0..0.3_f64), extra()).prop_map(
            |(base, min, extra)| {
                Length::Terms(LengthTerms {
                    base,
                    min,
                    extra,
                    ..LengthTerms::default()
                })
            }
        ),
    ]
}

fn axis() -> impl Strategy<Value = Axis> {
    (
        option::of(prop::sample::select(vec![
            Anchor::Start,
            Anchor::Centre,
            Anchor::End,
            Anchor::Stretch,
        ])),
        option::of(length()),
        option::of(length()),
        option::of(length()),
        extra(),
    )
        .prop_map(|(anchor, start, size, max, extra)| Axis {
            anchor,
            start,
            size,
            max,
            extra,
            ..Axis::default()
        })
}

fn colour() -> impl Strategy<Value = String> {
    "#[0-9A-F]{6}([0-9A-F]{2})?"
}

fn props() -> impl Strategy<Value = LayerProps> {
    let frame = (
        option::of(prop::sample::select(vec![Area::Canvas, Area::Safe])),
        option::of(axis()),
        option::of(axis()),
        option::of(0.1..4.0_f64),
        extra(),
    )
        .prop_map(|(area, x, y, aspect, extra)| Frame {
            area,
            x,
            y,
            aspect,
            extra,
        });
    let format = (
        option::of(length()),
        option::of(colour()),
        option::of(100.0..900.0_f64),
        option::of(any::<bool>()),
        extra(),
    )
        .prop_map(|(size, color, weight, italic, extra)| TextFormat {
            size,
            color,
            weight,
            italic,
            extra,
            ..TextFormat::default()
        });
    let fitting = (
        option::of(prop::sample::select(vec![
            FitMode::Fixed,
            FitMode::Shrink,
            FitMode::Fill,
        ])),
        option::of(any::<bool>()),
    )
        .prop_map(|(mode, consistent)| Fitting {
            mode,
            consistent,
            ..Fitting::default()
        });
    let filter = (
        prop::sample::select(vec![
            FilterType::Blur,
            FilterType::Brightness,
            FilterType::Vignette,
        ]),
        option::of(0.0..2.0_f64),
    )
        .prop_map(|(filter_type, amount)| Filter {
            filter_type,
            amount,
            radius: None,
            color: None,
            size: None,
            extra: Extra::new(),
        });
    (
        option::of(frame),
        option::of(-5.0..5.0_f64),
        option::of(any::<bool>()),
        option::of(0.0..=1.0_f64),
        option::of(prop::sample::select(vec![
            Blend::Normal,
            Blend::Multiply,
            Blend::Screen,
        ])),
        option::of(vec(filter, 0..2)),
        option::of(format),
        option::of(fitting),
        option::of(colour().prop_map(Paint::Colour)),
    )
        .prop_map(
            |(frame, z, hidden, opacity, blend, filters, format, fitting, fill)| LayerProps {
                frame,
                z,
                hidden,
                opacity,
                blend,
                filters,
                format,
                fitting,
                fill,
                ..LayerProps::default()
            },
        )
}

fn layer() -> impl Strategy<Value = Layer> {
    (
        "[a-z][a-z0-9-]{0,6}",
        prop::sample::select(vec![LayerType::Text, LayerType::Shape, LayerType::Group]),
        option::of("[A-Za-z ]{1,10}"),
        props(),
        extra(),
    )
        .prop_map(|(id, layer_type, name, mut props, extra)| {
            if layer_type == LayerType::Text {
                props.placeholder = Some(Placeholder::Lyrics);
            }
            let mut layer = Layer::new(&id, layer_type);
            layer.name = name;
            layer.props = props;
            layer.extra = extra;
            layer
        })
}

fn theme_item() -> impl Strategy<Value = Item> {
    let master = (
        "[a-z]{1,6}",
        "[A-Z][a-z]{0,8}",
        vec(layer(), 0..3),
        btree_map("[a-z]{1,6}", props(), 0..2),
    )
        .prop_map(|(id, name, layers, patches)| {
            let mut master = Master::new(&id, &name);
            master.layers = layers;
            master.layer_overrides = patches
                .into_iter()
                .map(|(k, props)| {
                    (
                        k.as_str().into(),
                        LayerPatch {
                            props,
                            extra: Extra::new(),
                        },
                    )
                })
                .collect();
            master
        });
    (
        option::of(colour()),
        vec(layer(), 0..4),
        vec(master, 0..3),
        extra(),
    )
        .prop_map(|(background, layers, masters, extra)| {
            let content = ThemeContent {
                background,
                layers,
                masters,
                extra,
                ..ThemeContent::default()
            };
            Item::new(
                ItemId::parse("0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a19").unwrap(),
                "Theme",
                Body::Theme {
                    core: Extra::new(),
                    content: Box::new(content),
                },
            )
        })
}
