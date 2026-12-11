// Solved rectangles are rounded to whole pixels, so exact comparisons are
// intended.
#![allow(clippy::float_cmp)]

use crate::panels::{self, default_layout, operator_panels};
use crate::store::{self, LayoutFile, LayoutStore, Screen, ScreenArrangement, StoreError};
use crate::{
    Axis, DropTarget, Edge, Layout, LayoutOp, LayoutSpec, Metrics, Node, NodeId, PanelId, Point,
    Rect, Size, hit_test, solve,
};

fn id(panel: &str) -> PanelId {
    PanelId::new(panel)
}

fn group_id(layout: &Layout, panel: &str) -> NodeId {
    layout.group_of(&id(panel)).unwrap().id()
}

fn group_panels(layout: &Layout, panel: &str) -> Vec<String> {
    layout
        .group_of(&id(panel))
        .unwrap()
        .panels()
        .iter()
        .map(|p| p.as_str().to_owned())
        .collect()
}

/// `a | b`, with `c` tabbed behind `b`.
fn simple() -> Layout {
    Layout::from_spec(LayoutSpec::row(vec![
        (0.5, LayoutSpec::tabs(&["a"])),
        (0.5, LayoutSpec::tabs(&["b", "c"])),
    ]))
}

// --- Tree operations -------------------------------------------------------

#[test]
fn from_spec_repairs_duplicates_and_empty_groups() {
    let layout = Layout::from_spec(LayoutSpec::row(vec![
        (1.0, LayoutSpec::tabs(&["a", "b"])),
        (1.0, LayoutSpec::tabs(&[])),
        (1.0, LayoutSpec::tabs(&["b"])),
    ]));
    layout.check().unwrap();
    // Only one group is left, so the split collapses away.
    assert!(matches!(layout.root(), Some(Node::Tabs(_))));
    assert_eq!(layout.open_panels(), vec![id("a"), id("b")]);
}

#[test]
fn move_into_tab_strip() {
    let layout = simple()
        .move_panel(
            &id("a"),
            DropTarget::Tabs {
                group: group_id(&simple(), "b"),
                index: 1,
            },
        )
        .unwrap();
    layout.check().unwrap();
    assert_eq!(group_panels(&layout, "a"), ["b", "a", "c"]);
    assert_eq!(layout.group_of(&id("a")).unwrap().active(), &id("a"));
    // The emptied group and then the split collapse.
    assert!(matches!(layout.root(), Some(Node::Tabs(_))));
}

#[test]
fn reorder_within_a_tab_strip() {
    let start = simple();
    let group = group_id(&start, "b");
    let layout = start
        .move_panel(&id("b"), DropTarget::Tabs { group, index: 1 })
        .unwrap();
    assert_eq!(group_panels(&layout, "b"), ["c", "b"]);
    let layout = layout
        .move_panel(&id("b"), DropTarget::Tabs { group, index: 0 })
        .unwrap();
    assert_eq!(group_panels(&layout, "b"), ["b", "c"]);
    let layout = layout
        .move_panel(&id("b"), DropTarget::Tabs { group, index: 99 })
        .unwrap();
    assert_eq!(group_panels(&layout, "b"), ["c", "b"]);
}

#[test]
fn split_on_every_edge() {
    for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
        let start = simple();
        let target = group_id(&start, "b");
        let layout = start
            .move_panel(
                &id("c"),
                DropTarget::Split {
                    group: target,
                    edge,
                },
            )
            .unwrap();
        layout.check().unwrap();
        assert_eq!(group_panels(&layout, "c"), ["c"]);
        assert_eq!(group_panels(&layout, "b"), ["b"]);
        let Some(Node::Split(root)) = layout.root() else {
            panic!("root should be a split");
        };
        assert_eq!(root.axis(), Axis::Horizontal);
        match edge {
            // Same axis as the root: flattened into three columns.
            Edge::Left | Edge::Right => {
                assert_eq!(root.children().len(), 3);
                assert_eq!(root.weights(), [0.5, 0.25, 0.25]);
                let order: Vec<_> = layout
                    .groups()
                    .iter()
                    .map(|g| g.panels()[0].as_str().to_owned())
                    .collect();
                if edge == Edge::Left {
                    assert_eq!(order, ["a", "c", "b"]);
                } else {
                    assert_eq!(order, ["a", "b", "c"]);
                }
            }
            Edge::Top | Edge::Bottom => {
                assert_eq!(root.children().len(), 2);
                let Node::Split(column) = &root.children()[1] else {
                    panic!("expected a column");
                };
                assert_eq!(column.axis(), Axis::Vertical);
                let first = match &column.children()[0] {
                    Node::Tabs(group) => group.panels()[0].as_str().to_owned(),
                    Node::Split(_) => panic!(),
                };
                assert_eq!(first, if edge == Edge::Top { "c" } else { "b" });
            }
        }
    }
}

#[test]
fn moving_the_only_panel_onto_its_own_group_does_nothing() {
    let start = simple();
    let group = group_id(&start, "a");
    for target in [
        DropTarget::Split {
            group,
            edge: Edge::Left,
        },
        DropTarget::Tabs { group, index: 0 },
    ] {
        assert_eq!(start.move_panel(&id("a"), target).unwrap(), start);
    }
}

#[test]
fn dock_against_window_edges() {
    let start = simple();
    let layout = start
        .move_panel(&id("c"), DropTarget::Window { edge: Edge::Bottom })
        .unwrap();
    layout.check().unwrap();
    let Some(Node::Split(root)) = layout.root() else {
        panic!()
    };
    assert_eq!(root.axis(), Axis::Vertical);
    assert_eq!(root.weights(), [0.75, 0.25]);

    let layout = start
        .move_panel(&id("c"), DropTarget::Window { edge: Edge::Left })
        .unwrap();
    let Some(Node::Split(root)) = layout.root() else {
        panic!()
    };
    assert_eq!(root.children().len(), 3);
    assert_eq!(layout.groups()[0].panels(), [id("c")]);
    assert!((root.weights()[0] - 0.25).abs() < 1e-6);
}

#[test]
fn unknown_targets_are_errors() {
    let layout = simple();
    let bad = NodeId::from_raw(999);
    assert!(
        layout
            .move_panel(
                &id("a"),
                DropTarget::Tabs {
                    group: bad,
                    index: 0
                }
            )
            .is_err()
    );
    assert!(layout.resize_splitter(bad, 0, 0.5).is_err());
    let Some(Node::Split(root)) = layout.root() else {
        panic!()
    };
    assert!(layout.resize_splitter(root.id(), 1, 0.5).is_err());
    assert!(layout.activate_panel(&id("nope")).is_err());
    assert!(layout.close_panel(&id("nope")).is_err());
}

#[test]
fn close_and_reopen_returns_to_the_same_group() {
    let start = simple();
    let layout = start.close_panel(&id("c")).unwrap();
    layout.check().unwrap();
    assert!(!layout.is_open(&id("c")));
    assert!(layout.is_closed(&id("c")));
    let layout = layout.reopen_panel(&id("c"));
    layout.check().unwrap();
    assert_eq!(group_panels(&layout, "c"), ["b", "c"]);
    assert_eq!(layout.group_of(&id("c")).unwrap().active(), &id("c"));
    assert_eq!(layout.closed().len(), 0);
}

#[test]
fn closing_a_lone_panel_collapses_its_group() {
    let layout = simple().close_panel(&id("a")).unwrap();
    layout.check().unwrap();
    assert!(matches!(layout.root(), Some(Node::Tabs(_))));
    // Its old neighbours are gone, so it reopens in the first group.
    let layout = layout.reopen_panel(&id("a"));
    assert_eq!(group_panels(&layout, "a"), ["b", "c", "a"]);
}

#[test]
fn closing_everything_then_reopening() {
    let mut layout = simple();
    for panel in ["a", "b", "c"] {
        layout = layout.close_panel(&id(panel)).unwrap();
        layout.check().unwrap();
    }
    assert!(layout.root().is_none());
    assert_eq!(layout.groups().len(), 0);
    let layout = layout.reopen_panel(&id("b"));
    layout.check().unwrap();
    assert_eq!(layout.open_panels(), [id("b")]);
}

#[test]
fn closing_the_active_tab_shows_its_neighbour() {
    let layout = Layout::from_spec(LayoutSpec::tabs(&["a", "b", "c"]))
        .activate_panel(&id("b"))
        .unwrap()
        .close_panel(&id("b"))
        .unwrap();
    assert_eq!(layout.groups()[0].active(), &id("c"));
}

#[test]
fn reopening_an_open_panel_shows_it() {
    let layout = simple().reopen_panel(&id("c"));
    assert_eq!(layout.group_of(&id("c")).unwrap().active(), &id("c"));
}

#[test]
fn activate_a_tab() {
    let layout = simple().activate_panel(&id("c")).unwrap();
    let group = layout.group_of(&id("c")).unwrap();
    assert_eq!(group.active(), &id("c"));
    assert_eq!(group.active_index(), 1);
}

#[test]
fn resize_splitter_is_clamped() {
    let layout = simple();
    let Some(Node::Split(root)) = layout.root() else {
        panic!()
    };
    let split = root.id();
    let resized = layout.resize_splitter(split, 0, 0.3).unwrap();
    assert!((resized.split(split).unwrap().weights()[0] - 0.3).abs() < 1e-6);
    for position in [-5.0, 0.0, 1.0, 7.0, f32::NAN, f32::INFINITY] {
        let resized = layout.resize_splitter(split, 0, position).unwrap();
        resized.check().unwrap();
    }
}

#[test]
fn ops_round_trip_through_json() {
    let op = LayoutOp::MovePanel {
        panel: id("live"),
        target: DropTarget::Split {
            group: NodeId::from_raw(3),
            edge: Edge::Right,
        },
    };
    let json = serde_json::to_string(&op).unwrap();
    assert_eq!(
        json,
        r#"{"op":"move_panel","panel":"live","target":{"kind":"split","group":3,"edge":"right"}}"#
    );
    assert_eq!(serde_json::from_str::<LayoutOp>(&json).unwrap(), op);
}

#[test]
fn apply_dispatches_and_resets() {
    let default = default_layout();
    let moved = default
        .apply(
            &LayoutOp::ClosePanel {
                panel: id(panels::MEDIA),
            },
            &default,
        )
        .unwrap();
    assert!(!moved.is_open(&id(panels::MEDIA)));
    assert_eq!(moved.apply(&LayoutOp::Reset, &default).unwrap(), default);
}

/// A tiny deterministic generator so the random test needs no dependency.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % below.max(1)
    }
}

#[test]
fn random_operations_keep_the_invariants() {
    let all = operator_panels();
    let default = default_layout();
    let edges = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];
    let mut rng = Lcg(7);
    let mut layout = default.clone();
    for step in 0..5_000 {
        let panel = all[rng.next(all.len())].clone();
        let groups: Vec<NodeId> = layout.groups().iter().map(|g| g.id()).collect();
        let group = groups.get(rng.next(groups.len())).copied();
        let op = match rng.next(8) {
            0 if group.is_some() => LayoutOp::MovePanel {
                panel,
                target: DropTarget::Tabs {
                    group: group.unwrap(),
                    index: rng.next(4),
                },
            },
            1 if group.is_some() => LayoutOp::MovePanel {
                panel,
                target: DropTarget::Split {
                    group: group.unwrap(),
                    edge: edges[rng.next(4)],
                },
            },
            2 => LayoutOp::MovePanel {
                panel,
                target: DropTarget::Window {
                    edge: edges[rng.next(4)],
                },
            },
            3 => LayoutOp::ClosePanel { panel },
            4 => LayoutOp::ReopenPanel { panel },
            5 => LayoutOp::ActivatePanel { panel },
            6 => {
                let solved = solve(&layout, Size::new(1400.0, 900.0), &Metrics::default());
                if solved.splitters.is_empty() {
                    continue;
                }
                let splitter = &solved.splitters[rng.next(solved.splitters.len())];
                #[allow(clippy::cast_precision_loss)]
                let delta = rng.next(800) as f32 - 400.0;
                LayoutOp::ResizeSplitter {
                    split: splitter.split,
                    handle: splitter.handle,
                    position: splitter.position_for_drag(delta),
                }
            }
            _ => {
                if rng.next(20) == 0 {
                    LayoutOp::Reset
                } else {
                    continue;
                }
            }
        };
        if let Ok(next) = layout.apply(&op, &default) {
            layout = next;
        }
        if let Err(problem) = layout.check() {
            panic!("step {step}: {op:?} broke the layout: {problem}");
        }
        // Every panel is accounted for exactly once.
        for panel in &all {
            assert!(
                layout.is_open(panel) || layout.is_closed(panel),
                "step {step}: {panel} went missing"
            );
        }
        // Solving and hit-testing never panic, at any size.
        #[allow(clippy::cast_precision_loss)]
        let size = Size::new(rng.next(2000) as f32, rng.next(1400) as f32);
        let solved = solve(&layout, size, &Metrics::default());
        check_solved(&layout, &solved);
        #[allow(clippy::cast_precision_loss)]
        let point = Point::new(rng.next(2000) as f32, rng.next(1400) as f32);
        let _ = hit_test(&solved, &all[rng.next(all.len())], point);
    }
}

// --- Solver ----------------------------------------------------------------

fn check_solved(layout: &Layout, solved: &crate::SolvedLayout) {
    let metrics = solved.metrics;
    assert_eq!(solved.groups.len(), layout.groups().len());
    assert!(solved.size.width >= solved.viewport.width);
    assert!(solved.size.height >= solved.viewport.height);
    let bounds = Rect::new(0.0, 0.0, solved.size.width, solved.size.height);
    for group in &solved.groups {
        assert!(
            group.content.width >= metrics.min_panel.width - 0.5,
            "{group:?}"
        );
        assert!(
            group.content.height >= metrics.min_panel.height - 0.5,
            "{group:?}"
        );
        assert!(group.rect.x >= 0.0 && group.rect.right() <= bounds.right() + 0.5);
        assert!(group.rect.y >= 0.0 && group.rect.bottom() <= bounds.bottom() + 0.5);
    }
    // Groups do not overlap each other or splitters.
    let rects: Vec<Rect> = solved
        .groups
        .iter()
        .map(|g| g.rect)
        .chain(solved.splitters.iter().map(|s| s.rect))
        .collect();
    for (i, a) in rects.iter().enumerate() {
        for b in &rects[i + 1..] {
            let overlap_w = a.right().min(b.right()) - a.x.max(b.x);
            let overlap_h = a.bottom().min(b.bottom()) - a.y.max(b.y);
            assert!(
                overlap_w <= 0.01 || overlap_h <= 0.01,
                "{a:?} overlaps {b:?}"
            );
        }
    }
}

#[test]
fn solve_default_layout_fills_the_window() {
    let layout = default_layout();
    let metrics = Metrics::default();
    let solved = solve(&layout, Size::new(1600.0, 900.0), &metrics);
    check_solved(&layout, &solved);
    assert_eq!(solved.size, Size::new(1600.0, 900.0));
    assert_eq!(solved.groups.len(), 4);
    assert_eq!(solved.splitters.len(), 3);

    // The three columns and two splitters cover the full width exactly.
    let top: Vec<&crate::SolvedGroup> = solved.groups.iter().filter(|g| g.rect.y == 0.0).collect();
    let widths: f32 = top.iter().map(|g| g.rect.width).sum::<f32>() + 2.0 * metrics.splitter;
    assert!((widths - 1600.0).abs() < 0.01);

    // Preview, in the middle column, gets its 36 %.
    let item = solved.group_of(&id(panels::PREVIEW)).unwrap();
    let available = 1600.0 - 2.0 * metrics.splitter;
    assert!((item.rect.width - (available * 0.36).round()).abs() <= 1.0);
    assert_eq!(item.tab_strip.height, metrics.tab_strip);
    assert_eq!(item.content.y, metrics.tab_strip);
    assert_eq!(item.content.height, 900.0 - metrics.tab_strip);
}

#[test]
fn tabs_are_as_wide_as_they_would_like_until_the_strip_is_short() {
    let layout = Layout::from_spec(LayoutSpec::tabs(&["a", "bbbb"]));
    let metrics = Metrics::default();
    let wanted = |panel: &PanelId, _active: bool| if panel.as_str() == "a" { 80.0 } else { 160.0 };
    let roomy = crate::solve_with_tabs(&layout, Size::new(800.0, 400.0), &metrics, &wanted);
    let widths: Vec<f32> = roomy.groups[0].tabs.iter().map(|t| t.rect.width).collect();
    assert_eq!(widths, [80.0, 160.0]);
    assert_eq!(roomy.groups[0].tabs[1].rect.x, 80.0);

    // Too short for both: the tab that isn't showing folds to its icon, and
    // the showing one keeps its name.
    let short = crate::solve_with_tabs(&layout, Size::new(216.0, 400.0), &metrics, &wanted);
    let widths: Vec<f32> = short.groups[0].tabs.iter().map(|t| t.rect.width).collect();
    assert_eq!(widths, [80.0, metrics.icon_tab_width]);
    assert_eq!(short.groups[0].tabs[1].rect.x, 80.0);
}

#[test]
fn solve_keeps_minimum_sizes_in_a_narrow_window() {
    let layout = default_layout();
    let metrics = Metrics::default();
    let solved = solve(&layout, Size::new(420.0, 200.0), &metrics);
    check_solved(&layout, &solved);
    // Three columns at minimum width plus two splitters: the first, with
    // the Service, as wide as its toolbar needs.
    let service = crate::panels::min_width(&id(crate::panels::SERVICE)).unwrap();
    let min_width = service + 2.0 * metrics.min_panel.width + 2.0 * metrics.splitter;
    assert_eq!(solved.size.width, min_width);
    let min_height = 2.0 * (metrics.tab_strip + metrics.min_panel.height) + metrics.splitter;
    assert_eq!(solved.size.height, min_height);
}

#[test]
fn solve_gives_small_weights_their_minimum() {
    let layout = Layout::from_spec(LayoutSpec::row(vec![
        (0.05, LayoutSpec::tabs(&["a"])),
        (0.95, LayoutSpec::tabs(&["b"])),
    ]));
    let metrics = Metrics::default();
    let solved = solve(&layout, Size::new(1000.0, 600.0), &metrics);
    check_solved(&layout, &solved);
    let a = solved.group_of(&id("a")).unwrap();
    assert_eq!(a.rect.width, metrics.min_panel.width);
    let b = solved.group_of(&id("b")).unwrap();
    assert_eq!(
        b.rect.width,
        1000.0 - metrics.min_panel.width - metrics.splitter
    );
}

#[test]
fn solve_empty_layout() {
    let solved = solve(
        &Layout::default(),
        Size::new(800.0, 600.0),
        &Metrics::default(),
    );
    assert_eq!(solved.groups.len(), 0);
    assert_eq!(solved.splitters.len(), 0);
    assert_eq!(solved.size, Size::new(800.0, 600.0));
}

#[test]
fn tabs_fold_to_icons_then_shrink() {
    let metrics = Metrics::default();
    let layout = Layout::from_spec(LayoutSpec::tabs(&["a", "b", "c"]));
    let wide = solve(&layout, Size::new(1000.0, 600.0), &metrics);
    assert!(
        wide.groups[0]
            .tabs
            .iter()
            .all(|t| t.rect.width == metrics.max_tab_width)
    );
    // Tabs that aren't showing fold to their icons first.
    let narrow = solve(&layout, Size::new(300.0, 600.0), &metrics);
    let widths: Vec<f32> = narrow.groups[0].tabs.iter().map(|t| t.rect.width).collect();
    assert_eq!(
        widths,
        [
            metrics.max_tab_width,
            metrics.icon_tab_width,
            metrics.icon_tab_width
        ]
    );
    assert_eq!(narrow.groups[0].tabs[2].rect.x, 240.0);
    assert!(narrow.groups[0].tabs.iter().all(|t| !t.hidden));
    // Narrower still, the tabs that don't fit beside the ⋯ button are
    // hidden (it lists them); the showing tab keeps its name.
    let tight = solve(&layout, Size::new(272.0, 600.0), &metrics);
    let tabs = &tight.groups[0].tabs;
    let hidden: Vec<bool> = tabs.iter().map(|t| t.hidden).collect();
    assert_eq!(hidden, [false, false, true]);
    assert_eq!(tabs[0].rect.width, metrics.max_tab_width);
    assert_eq!(tabs[1].rect.x, metrics.max_tab_width);
    assert_eq!(tabs[2].rect.width, 0.0);
}

#[test]
fn the_showing_tab_always_shows_beside_the_overflow_button() {
    let metrics = Metrics::default();
    let mut layout = Layout::from_spec(LayoutSpec::tabs(&["a", "b", "c"]));
    layout = layout.activate_panel(&"c".into()).unwrap();
    // The showing tab is last: it shows, first along the strip, and the
    // others that don't fit are hidden.
    let solved = solve(&layout, Size::new(272.0, 600.0), &metrics);
    let tabs = &solved.groups[0].tabs;
    let hidden: Vec<bool> = tabs.iter().map(|t| t.hidden).collect();
    assert_eq!(hidden, [false, true, false]);
    assert_eq!(tabs[0].rect.x, 0.0);
    assert_eq!(tabs[2].rect.x, metrics.icon_tab_width);
    assert_eq!(tabs[2].rect.width, metrics.max_tab_width);
    // Nothing runs past the strip and its ⋯ button.
    assert!(tabs[2].rect.right() <= 272.0 - metrics.overflow_width);
}

#[test]
fn the_service_and_library_are_never_too_narrow_for_their_tools() {
    let metrics = Metrics::default();
    let layout = Layout::from_spec(LayoutSpec::row(vec![
        (0.01, LayoutSpec::tabs(&[crate::panels::SERVICE])),
        (
            0.01,
            LayoutSpec::tabs(&[crate::panels::SONGS, crate::panels::MEDIA]),
        ),
        (0.98, LayoutSpec::tabs(&[crate::panels::PREVIEW])),
    ]));
    let solved = solve(&layout, Size::new(1200.0, 600.0), &metrics);
    let width = |panel: &str| solved.group_of(&id(panel)).unwrap().rect.width;
    assert_eq!(width(crate::panels::SERVICE), 300.0);
    assert_eq!(width(crate::panels::SONGS), 220.0);
}

#[test]
fn splitter_drag_respects_minimum_sizes() {
    let layout = simple();
    let metrics = Metrics::default();
    let solved = solve(&layout, Size::new(1006.0, 600.0), &metrics);
    let splitter = &solved.splitters[0];
    assert_eq!(splitter.before, 500.0);
    assert_eq!(splitter.after, 500.0);
    assert_eq!(splitter.rect, Rect::new(500.0, 0.0, 6.0, 600.0));
    assert!((splitter.position_for_drag(100.0) - 0.6).abs() < 1e-6);
    let far_left = splitter.position_for_drag(-10_000.0);
    assert!((far_left - metrics.min_panel.width / 1000.0).abs() < 1e-6);

    let resized = layout
        .resize_splitter(
            splitter.split,
            splitter.handle,
            splitter.position_for_drag(100.0),
        )
        .unwrap();
    let solved = solve(&resized, Size::new(1006.0, 600.0), &metrics);
    assert_eq!(solved.splitters[0].before, 600.0);
}

// --- Hit-testing -----------------------------------------------------------

fn simple_solved() -> (Layout, crate::SolvedLayout) {
    let layout = simple();
    let solved = solve(&layout, Size::new(1006.0, 600.0), &Metrics::default());
    (layout, solved)
}

#[test]
fn hit_tab_strip_positions() {
    let (layout, solved) = simple_solved();
    let group = group_id(&layout, "b");
    // Group b starts at x = 506; tabs are 200 wide.
    let strip_y = 10.0;
    let cases = [(510.0, 0, 506.0), (650.0, 1, 705.0), (950.0, 2, 905.0)];
    for (x, index, marker) in cases {
        let hit = hit_test(&solved, &id("a"), Point::new(x, strip_y)).unwrap();
        assert_eq!(hit.target, DropTarget::Tabs { group, index });
        assert_eq!(hit.preview.height, solved.metrics.tab_strip);
        assert!((hit.preview.x - marker).abs() < 0.01, "{hit:?}");
    }
    // Tabs at the very top beat the window's top edge band.
    let hit = hit_test(&solved, &id("a"), Point::new(650.0, 1.0)).unwrap();
    assert!(matches!(hit.target, DropTarget::Tabs { .. }));
    // Dragging c within its own strip: positions ignore c itself.
    let hit = hit_test(&solved, &id("c"), Point::new(950.0, strip_y)).unwrap();
    assert_eq!(hit.target, DropTarget::Tabs { group, index: 1 });
}

#[test]
fn hit_group_edges_and_centre() {
    let (layout, solved) = simple_solved();
    let group = group_id(&layout, "b");
    let rect = solved.group_of(&id("b")).unwrap().rect;
    let content = solved.group_of(&id("b")).unwrap().content;
    let centre = Point::new(
        content.x + content.width / 2.0,
        content.y + content.height / 2.0,
    );

    let hit = hit_test(&solved, &id("a"), centre).unwrap();
    assert_eq!(hit.target, DropTarget::Tabs { group, index: 2 });
    assert_eq!(hit.preview, content);

    let cases = [
        (Point::new(content.x + 20.0, centre.y), Edge::Left),
        (Point::new(content.right() - 30.0, centre.y), Edge::Right),
        (Point::new(centre.x, content.y + 10.0), Edge::Top),
        (Point::new(centre.x, content.bottom() - 30.0), Edge::Bottom),
    ];
    for (point, edge) in cases {
        let hit = hit_test(&solved, &id("a"), point).unwrap();
        assert_eq!(hit.target, DropTarget::Split { group, edge }, "{point:?}");
        match edge {
            Edge::Left => assert_eq!(hit.preview, Rect::new(rect.x, 0.0, 250.0, 600.0)),
            Edge::Right => assert_eq!(hit.preview, Rect::new(rect.x + 250.0, 0.0, 250.0, 600.0)),
            Edge::Top => assert_eq!(hit.preview, Rect::new(rect.x, 0.0, 500.0, 300.0)),
            Edge::Bottom => assert_eq!(hit.preview, Rect::new(rect.x, 300.0, 500.0, 300.0)),
        }
    }
}

#[test]
fn hit_own_group_centre_and_lone_group_is_nothing() {
    let (_, solved) = simple_solved();
    // c is already in group b: its centre does nothing, but its edges split.
    let content = solved.group_of(&id("b")).unwrap().content;
    let centre = Point::new(
        content.x + content.width / 2.0,
        content.y + content.height / 2.0,
    );
    assert!(hit_test(&solved, &id("c"), centre).is_none());
    assert!(hit_test(&solved, &id("c"), Point::new(content.x + 30.0, centre.y)).is_some());
    // a is alone in its group: nothing on it at all.
    let a = solved.group_of(&id("a")).unwrap().content;
    assert!(hit_test(&solved, &id("a"), Point::new(a.x + 30.0, 300.0)).is_none());
    assert!(hit_test(&solved, &id("a"), Point::new(a.x + 100.0, 10.0)).is_none());
}

#[test]
fn hit_splitters_and_outside_are_nothing() {
    let (_, solved) = simple_solved();
    assert!(hit_test(&solved, &id("a"), Point::new(502.0, 300.0)).is_none());
    assert!(hit_test(&solved, &id("a"), Point::new(-5.0, 300.0)).is_none());
    assert!(hit_test(&solved, &id("a"), Point::new(300.0, 900.0)).is_none());
}

#[test]
fn hit_window_edges() {
    let (_, solved) = simple_solved();
    let hit = hit_test(&solved, &id("c"), Point::new(1000.0, 300.0)).unwrap();
    assert_eq!(hit.target, DropTarget::Window { edge: Edge::Right });
    assert_eq!(hit.preview, Rect::new(1006.0 - 252.0, 0.0, 252.0, 600.0));
    let hit = hit_test(&solved, &id("c"), Point::new(300.0, 595.0)).unwrap();
    assert_eq!(hit.target, DropTarget::Window { edge: Edge::Bottom });
    // With one lone panel there is nowhere to go.
    let lone = Layout::from_spec(LayoutSpec::tabs(&["a"]));
    let solved = solve(&lone, Size::new(800.0, 600.0), &Metrics::default());
    assert!(hit_test(&solved, &id("a"), Point::new(2.0, 300.0)).is_none());
}

#[test]
fn hit_then_move_matches_the_preview() {
    let (layout, solved) = simple_solved();
    let content = solved.group_of(&id("b")).unwrap().content;
    let hit = hit_test(&solved, &id("c"), Point::new(content.x + 30.0, 300.0)).unwrap();
    let moved = layout.move_panel(&id("c"), hit.target).unwrap();
    let solved = solve(&moved, Size::new(1006.0, 600.0), &Metrics::default());
    let c = solved.group_of(&id("c")).unwrap().rect;
    // c now sits at the left of where b was, where the preview showed (give
    // or take the new splitter).
    assert!((c.x - hit.preview.x).abs() <= 6.0, "{c:?} vs {hit:?}");
    assert!(
        (c.width - hit.preview.width).abs() <= 6.0,
        "{c:?} vs {hit:?}"
    );
}

// --- Persistence -----------------------------------------------------------

fn screens() -> ScreenArrangement {
    ScreenArrangement::new(vec![
        Screen::new(Some("Projector".into()), 3024, 0, 1920, 1080, 1.0),
        Screen::new(Some("Built-in".into()), 0, 0, 3024, 1964, 2.0),
    ])
}

#[test]
fn screen_key_is_readable_and_order_independent() {
    assert_eq!(screens().key(), "1512x982@2(0,0)+1920x1080@1(3024,0)");
    let reversed = ScreenArrangement::new(screens().screens().iter().rev().cloned().collect());
    assert_eq!(reversed.key(), screens().key());
    assert_eq!(ScreenArrangement::default().key(), "unknown");
}

#[test]
fn layout_round_trips_through_json() {
    let layout = default_layout()
        .move_panel(&id(panels::LIVE), DropTarget::Window { edge: Edge::Bottom })
        .unwrap()
        .close_panel(&id(panels::MEDIA))
        .unwrap();
    let json = serde_json::to_string_pretty(&layout).unwrap();
    let back: Layout = serde_json::from_str(&json).unwrap();
    assert_eq!(back, layout);
}

#[test]
fn unknown_fields_survive_load_and_save() {
    let text = r#"{
        "format": "opal.layouts",
        "version": 1,
        "future_file_field": {"a": 1},
        "layouts": {
            "800x600@1(0,0)": {
                "screens": [{"x": 0, "y": 0, "width": 800, "height": 600, "scale": 1.0, "hdr": true}],
                "last_used": 4,
                "pinned": true,
                "layout": {
                    "theme_hint": "compact",
                    "root": {
                        "kind": "split", "id": 1, "axis": "horizontal",
                        "weights": [0.5, 0.5], "colour": "blue",
                        "children": [
                            {"kind": "tabs", "id": 2, "panels": ["a"], "active": "a", "locked": true},
                            {"kind": "tabs", "id": 3, "panels": ["b"], "active": "b"}
                        ]
                    },
                    "closed": [{"panel": "c", "neighbours": ["b"], "floating": {"x": 4}}]
                }
            }
        }
    }"#;
    let file = store::parse(text).unwrap();
    let saved = serde_json::to_value(&file).unwrap();
    assert_eq!(saved["future_file_field"]["a"], 1);
    let entry = &saved["layouts"]["800x600@1(0,0)"];
    assert_eq!(entry["pinned"], true);
    assert_eq!(entry["screens"][0]["hdr"], true);
    assert_eq!(entry["layout"]["theme_hint"], "compact");
    assert_eq!(entry["layout"]["root"]["colour"], "blue");
    assert_eq!(entry["layout"]["root"]["children"][0]["locked"], true);
    assert_eq!(entry["layout"]["closed"][0]["floating"]["x"], 4);

    // Unknown fields also survive operations on other parts of the tree.
    let layout = &file.layouts["800x600@1(0,0)"].layout;
    let changed = layout
        .activate_panel(&id("b"))
        .unwrap()
        .reopen_panel(&id("c"));
    let value = serde_json::to_value(&changed).unwrap();
    assert_eq!(value["root"]["children"][0]["locked"], true);
    assert_eq!(value["root"]["colour"], "blue");
}

#[test]
fn damaged_layouts_are_repaired_on_load() {
    let text = r#"{
        "format": "opal.layouts", "version": 1,
        "layouts": { "x": { "layout": { "root": {
            "kind": "split", "axis": "vertical", "weights": [0, -1, "NaN"],
            "children": [
                {"kind": "tabs", "panels": ["a", "a"]},
                {"kind": "tabs", "panels": []},
                {"kind": "split", "axis": "vertical", "children": [
                    {"kind": "tabs", "id": 5, "panels": ["b"], "active": "zzz"},
                    {"kind": "tabs", "id": 5, "panels": ["a", "c"]}
                ]}
            ]
        }}}}
    }"#;
    // "NaN" is not a number, so this file is unreadable rather than repaired.
    assert!(matches!(store::parse(text), Err(StoreError::Unreadable(_))));
    let text = text.replace("\"NaN\"", "0.0");
    let file = store::parse(&text).unwrap();
    let layout = &file.layouts["x"].layout;
    layout.check().unwrap();
    assert_eq!(layout.open_panels(), [id("a"), id("b"), id("c")]);
}

#[test]
fn files_from_newer_versions_or_other_formats_are_refused() {
    let newer = r#"{"format": "opal.layouts", "version": 2, "layouts": {}}"#;
    assert!(matches!(
        store::parse(newer),
        Err(StoreError::NewerVersion(2))
    ));
    assert!(matches!(
        store::parse(r#"{"version": 1}"#),
        Err(StoreError::Unreadable(_))
    ));
    assert!(matches!(
        store::parse("not json"),
        Err(StoreError::Unreadable(_))
    ));
}

#[test]
fn reconcile_drops_unknown_and_adds_missing_panels() {
    let default = default_layout();
    let saved = Layout::from_spec(LayoutSpec::row(vec![
        (0.5, LayoutSpec::tabs(&[panels::SERVICE, "retired-panel"])),
        (0.5, LayoutSpec::tabs(&["retired-too"])),
    ]));
    let layout = saved.reconcile(&operator_panels(), &default);
    layout.check().unwrap();
    let mut open = layout.open_panels();
    open.sort();
    let mut all = operator_panels();
    all.sort();
    assert_eq!(open, all);
    assert!(!layout.is_open(&id("retired-panel")));
    // Missing panels did not steal the active tab.
    assert_eq!(layout.groups()[0].active(), &id(panels::SERVICE));

    // A closed panel stays closed.
    let closed = default.close_panel(&id(panels::MEDIA)).unwrap();
    let layout = closed.reconcile(&operator_panels(), &default);
    assert!(layout.is_closed(&id(panels::MEDIA)));
}

#[test]
fn store_saves_per_screen_arrangement() {
    let dir = std::env::temp_dir().join(format!("opal-docking-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("nested").join(store::FILE_NAME);
    let default = default_layout();
    let known = operator_panels();

    let (mut store, error) = LayoutStore::open(&path);
    assert!(error.is_none());
    assert_eq!(store.layout_for(&screens(), &known, &default), default);

    let two_screens = default.close_panel(&id(panels::MEDIA)).unwrap();
    store.remember(&screens(), &two_screens);
    let laptop = ScreenArrangement::new(vec![Screen::new(None, 0, 0, 3024, 1964, 2.0)]);
    let laptop_layout = default
        .move_panel(&id(panels::LIVE), DropTarget::Window { edge: Edge::Top })
        .unwrap();
    store.remember(&laptop, &laptop_layout);
    store.save().unwrap();

    let (store, error) = LayoutStore::open(&path);
    assert!(error.is_none(), "{error:?}");
    assert_eq!(store.layout_for(&screens(), &known, &default), two_screens);
    assert_eq!(store.layout_for(&laptop, &known, &default), laptop_layout);
    // An arrangement never seen before gets the most recently used layout.
    let other = ScreenArrangement::new(vec![Screen::new(None, 0, 0, 1280, 720, 1.0)]);
    assert_eq!(store.layout_for(&other, &known, &default), laptop_layout);

    // A damaged file is set aside on save, not lost.
    std::fs::write(&path, "{ damaged").unwrap();
    let (mut store, error) = LayoutStore::open(&path);
    assert!(matches!(error, Some(StoreError::Unreadable(_))));
    store.remember(&laptop, &default);
    store.save().unwrap();
    let aside = std::fs::read_to_string(dir.join("nested/layouts.unreadable.json")).unwrap();
    assert_eq!(aside, "{ damaged");
    assert!(LayoutStore::open(&path).1.is_none());

    // A newer version's file is never overwritten.
    let newer = r#"{"format": "opal.layouts", "version": 9}"#;
    std::fs::write(&path, newer).unwrap();
    let (mut store, error) = LayoutStore::open(&path);
    assert!(matches!(error, Some(StoreError::NewerVersion(9))));
    store.remember(&laptop, &default);
    assert!(store.save().is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn empty_file_struct_is_current_version() {
    let file = LayoutFile::default();
    assert_eq!(file.format, store::FORMAT);
    assert_eq!(file.version, store::VERSION);
}
