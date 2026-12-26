//! The last of the preset shapes: callouts with more than one arrow,
//! arrows that curve and go round, ribbons, gears, action buttons, tabs
//! and a few more.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::more::{Adjust, angle, body, edge, quad, solid};
use super::rare::{moved, round};
use super::{Outline, Pen, Segment, closed, ellipse, rounded};

/// The outlines of the preset shape `name`, if it is one of these.
pub(super) fn preset(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    arrow_callouts(name, w, h, adj)
        .or_else(|| circular(name, w, h, adj))
        .or_else(|| curved(name, w, h, adj))
        .or_else(|| ribbons(name, w, h, adj))
        .or_else(|| buttons(name, w, h))
        .or_else(|| tabs(name, w, h))
        .or_else(|| others(name, w, h, adj))
}

/// The points of a quarter of a shape, from the middle of its top round
/// to the middle of its right side, mirrored into the whole of it.
fn quartered(quarter: &[(f64, f64)], w: f64, h: f64) -> Vec<Segment> {
    let mut half: Vec<(f64, f64)> = quarter.to_vec();
    half.extend(quarter.iter().rev().skip(1).map(|(x, y)| (*x, h - y)));
    let mut all = half.clone();
    all.extend(
        half.iter()
            .rev()
            .skip(1)
            .take(half.len().saturating_sub(2))
            .map(|(x, y)| (w - x, *y)),
    );
    closed(&all)
}

/// A box with arrows out of two sides, or all four.
fn arrow_callouts(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let short = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let usual = if name == "quadArrowCallout" {
        18_515.0
    } else {
        25_000.0
    };
    let head = short * adj("adj2", usual).clamp(0.0, 0.5);
    let stem = (short * adj("adj1", usual) / 2.0).clamp(0.0, head);
    let long = short * adj("adj3", usual).clamp(0.0, 0.5);
    let share = adj("adj4", 48_123.0).clamp(0.0, 1.0);
    let (bx, by) = (w * share / 2.0, h * share / 2.0);
    let quarter = match name {
        "leftRightArrowCallout" => {
            let long = long.min(cx - bx).max(0.0);
            vec![
                (cx, 0.0),
                (cx + bx, 0.0),
                (cx + bx, cy - stem),
                (w - long, cy - stem),
                (w - long, cy - head),
                (w, cy),
            ]
        }
        "upDownArrowCallout" => {
            let long = long.min(cy - by).max(0.0);
            vec![
                (cx, 0.0),
                (cx + head, long),
                (cx + stem, long),
                (cx + stem, cy - by),
                (w, cy - by),
                (w, cy),
            ]
        }
        "quadArrowCallout" => {
            let (across, down) = (long.min(cx - bx).max(0.0), long.min(cy - by).max(0.0));
            vec![
                (cx, 0.0),
                (cx + head, down),
                (cx + stem, down),
                (cx + stem, cy - by),
                (cx + bx, cy - by),
                (cx + bx, cy - stem),
                (w - across, cy - stem),
                (w - across, cy - head),
                (w, cy),
            ]
        }
        _ => return None,
    };
    Some(vec![solid(quartered(&quarter, w, h))])
}

/// An arrow that goes round part of a ring, with a head at its end, or
/// at both.
fn circular(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let both = match name {
        "circularArrow" | "leftCircularArrow" => false,
        "leftRightCircularArrow" => true,
        _ => return None,
    };
    let short = w.min(h);
    let wide = short * adj("adj5", 12_500.0).clamp(0.0, 0.25);
    let thick = (short * adj("adj1", 12_500.0) / 2.0).clamp(0.0, wide);
    // The head is this much of a turn long; the band starts and ends
    // that far short of where the heads' points are.
    let head = angle(adj("adj2", 1_142_319.0)).abs().clamp(0.0, FRAC_PI_2);
    let (from, to) = if name == "circularArrow" {
        (
            angle(adj("adj4", 10_800_000.0)),
            angle(adj("adj3", 20_457_681.0)),
        )
    } else {
        // Over the top, from a little past the left to a little short of
        // the right.
        (PI + if both { head } else { 0.0 }, TAU - head)
    };
    let to = if to <= from { to + TAU } else { to };
    let centre = (w / 2.0, h / 2.0);
    let middle = ((w / 2.0 - wide).max(0.0), (h / 2.0 - wide).max(0.0));
    let ring = |out: f64| (middle.0 + out, middle.1 + out);
    let at = |out: f64, turn: f64| {
        let (rx, ry) = ring(out);
        (centre.0 + rx * turn.cos(), centre.1 + ry * turn.sin())
    };
    let start = at(thick, from);
    let mut pen = Pen::start(start.0, start.1);
    round(&mut pen, centre, ring(thick), from, to);
    for (out, turn) in [(wide, to), (0.0, to + head), (-wide, to), (-thick, to)] {
        let (x, y) = at(out, turn);
        pen.to(x, y);
    }
    round(&mut pen, centre, ring(-thick), to, from);
    if both {
        for (out, turn) in [(-wide, from), (0.0, from - head), (wide, from)] {
            let (x, y) = at(out, turn);
            pen.to(x, y);
        }
    }
    pen.close();
    let outline = pen.done();
    Some(vec![solid(if name == "leftCircularArrow" {
        moved(&outline, |x, y| (w - x, y))
    } else {
        outline
    })])
}

/// A band that curves round one side to an arrowhead, and a swoosh.
fn curved(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    if name == "swooshArrow" {
        let short = w.min(h);
        let head = short * adj("adj2", 16_667.0).clamp(0.0, 0.5);
        let thick = (short * adj("adj1", 25_000.0) / 4.0).min(head);
        let (back, tip) = (w - short / 4.0, head.max(h / 8.0));
        let mut pen = Pen::start(0.0, h);
        quad(&mut pen, (w * 0.3, h * 0.2), (back, tip - thick));
        pen.to(back, tip - head)
            .to(w, tip)
            .to(back, tip + head)
            .to(back, tip + thick);
        quad(&mut pen, (w * 0.4, h * 0.4), (0.0, h));
        pen.close();
        return Some(vec![solid(pen.done())]);
    }
    // Each is the one that points right, turned or seen in a mirror.
    let (turned, mirrored) = match name {
        "curvedRightArrow" => (false, false),
        "curvedLeftArrow" => (false, true),
        "curvedDownArrow" => (true, false),
        "curvedUpArrow" => (true, true),
        _ => return None,
    };
    let (across, down) = if turned { (h, w) } else { (w, h) };
    let short = across.min(down);
    let head = (short * adj("adj2", 50_000.0)).clamp(0.0, down);
    let thick = (short * adj("adj1", 25_000.0)).clamp(0.0, head);
    let long = (short * adj("adj3", 25_000.0)).clamp(0.0, across);
    let back = across - long;
    let point = down - head / 2.0;
    let (outer, inner) = (point + thick / 2.0, point - thick / 2.0);
    let mut pen = Pen::start(across, 0.0);
    pen.corner(0.0, outer / 2.0, true)
        .corner(back, outer, false)
        .to(back, down)
        .to(across, point)
        .to(back, down - head)
        .to(back, inner);
    let reach = thick.min(back);
    pen.corner(reach, f64::midpoint(thick, inner), true)
        .corner(across, thick, false)
        .close();
    let outline = pen.done();
    Some(vec![solid(moved(&outline, |x, y| {
        match (turned, mirrored) {
            (false, false) => (x, y),
            (false, true) => (w - x, y),
            (true, false) => (y, x),
            (true, true) => (y, h - x),
        }
    }))])
}

/// `points` joined up, their straight edges bowed: `bow` lower at the
/// sides than in the middle.
fn bowed(points: &[(f64, f64)], w: f64, h: f64, bow: f64) -> Vec<Segment> {
    const PIECES: u32 = 12;
    let bend = |(x, y): (f64, f64)| {
        let along = if w > 0.0 { x / w } else { 0.0 };
        let sag = bow * (1.0 - 4.0 * along * (1.0 - along));
        (x, y * (h - bow) / h.max(f64::MIN_POSITIVE) + sag)
    };
    let mut curve = Vec::with_capacity(points.len() * PIECES as usize);
    for (place, from) in points.iter().enumerate() {
        let to = points[(place + 1) % points.len()];
        for piece in 0..PIECES {
            let part = f64::from(piece) / f64::from(PIECES);
            curve.push(bend((
                from.0 + (to.0 - from.0) * part,
                from.1 + (to.1 - from.1) * part,
            )));
        }
    }
    closed(&curve)
}

/// Ribbons: a banner with a tail each side, straight or bowed, and a
/// ribbon with an arrow at each end.
fn ribbons(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    if name == "leftRightRibbon" {
        let drop = h * adj("adj3", 16_667.0).clamp(0.0, 0.333);
        let tall = h - drop;
        let long = (w * adj("adj2", 50_000.0) / 2.0).clamp(0.0, w / 2.0);
        let thick = tall * adj("adj1", 50_000.0).clamp(0.0, 1.0) / 2.0;
        let (cx, lap) = (w / 2.0, w / 32.0);
        let (upper, lower) = (tall / 2.0, drop + tall / 2.0);
        return Some(vec![
            solid(closed(&[
                (w, lower),
                (w - long, drop),
                (w - long, lower - thick),
                (cx - lap, lower - thick),
                (cx - lap, lower + thick),
                (w - long, lower + thick),
                (w - long, h),
            ])),
            solid(closed(&[
                (0.0, upper),
                (long, 0.0),
                (long, upper - thick),
                (cx + lap, upper - thick),
                (cx + lap, upper + thick),
                (long, upper + thick),
                (long, tall),
            ])),
        ]);
    }
    // Each is the one whose banner is at the top, bowed or upside down.
    let (curved, upside_down) = match name {
        "ribbon2" => (false, false),
        "ribbon" => (false, true),
        "ellipseRibbon2" => (true, false),
        "ellipseRibbon" => (true, true),
        _ => return None,
    };
    let usual = if curved { 25_000.0 } else { 16_667.0 };
    let drop = h * adj("adj1", usual).clamp(0.0, 0.333);
    let banner = w * adj("adj2", 50_000.0).clamp(0.25, 0.75);
    let left = (w - banner) / 2.0;
    let right = left + banner;
    let (fold, notch) = (w / 16.0, w / 8.0);
    let bow = if curved {
        h * adj("adj3", 12_500.0).clamp(0.0, 0.333)
    } else {
        0.0
    };
    let tail = |from: f64, to: f64, end: f64| {
        [
            (from, drop),
            (to, drop),
            (to, h),
            (from, h),
            (end, f64::midpoint(drop, h)),
        ]
    };
    let parts: [&[(f64, f64)]; 5] = [
        &tail(0.0, left, notch.min(left)),
        &tail(w, right, w - notch.min(left)),
        &[(left, h), (left + fold, h - drop), (left, h - drop)],
        &[(right, h), (right - fold, h - drop), (right, h - drop)],
        &[
            (left, 0.0),
            (right, 0.0),
            (right, h - drop),
            (left, h - drop),
        ],
    ];
    Some(
        parts
            .iter()
            .map(|points| {
                let outline = if curved {
                    bowed(points, w, h, bow)
                } else {
                    closed(points)
                };
                solid(if upside_down {
                    moved(&outline, |x, y| (x, h - y))
                } else {
                    outline
                })
            })
            .collect(),
    )
}

/// A closed figure's corners.
type Figure = Vec<(f64, f64)>;

/// The picture on an action button, in a square one unit a side: its
/// closed figures, and whether each is the other way round (as seen in a
/// mirror).
fn button_picture(name: &str) -> Option<(Vec<Figure>, bool)> {
    let triangle = vec![(0.125, 0.1), (0.875, 0.5), (0.125, 0.9)];
    let ended = vec![
        vec![(0.05, 0.1), (0.7, 0.5), (0.05, 0.9)],
        vec![(0.78, 0.1), (0.95, 0.1), (0.95, 0.9), (0.78, 0.9)],
    ];
    Some(match name {
        "Blank" | "Help" | "Information" => (Vec::new(), false),
        "Home" => (
            vec![
                vec![
                    (0.5, 0.0),
                    (1.0, 0.5),
                    (0.875, 0.5),
                    (0.875, 1.0),
                    (0.125, 1.0),
                    (0.125, 0.5),
                    (0.0, 0.5),
                ],
                vec![(0.4, 1.0), (0.4, 0.65), (0.6, 0.65), (0.6, 1.0)],
            ],
            false,
        ),
        "ForwardNext" => (vec![triangle], false),
        "BackPrevious" => (vec![triangle], true),
        "End" => (ended, false),
        "Beginning" => (ended, true),
        "Return" => (
            vec![vec![
                (0.0, 0.3),
                (0.25, 0.05),
                (0.25, 0.2),
                (0.75, 0.2),
                (1.0, 0.45),
                (1.0, 0.7),
                (0.75, 0.95),
                (0.1, 0.95),
                (0.1, 0.75),
                (0.68, 0.75),
                (0.8, 0.63),
                (0.8, 0.52),
                (0.68, 0.4),
                (0.25, 0.4),
                (0.25, 0.55),
            ]],
            false,
        ),
        "Document" => (
            vec![
                vec![
                    (0.15, 0.0),
                    (0.65, 0.0),
                    (0.85, 0.2),
                    (0.85, 1.0),
                    (0.15, 1.0),
                ],
                vec![(0.65, 0.0), (0.65, 0.2), (0.85, 0.2)],
            ],
            false,
        ),
        "Sound" => (
            vec![
                vec![
                    (0.0, 0.35),
                    (0.25, 0.35),
                    (0.55, 0.1),
                    (0.55, 0.9),
                    (0.25, 0.65),
                    (0.0, 0.65),
                ],
                vec![(0.7, 0.5), (1.0, 0.5)],
                vec![(0.7, 0.38), (0.95, 0.18)],
                vec![(0.7, 0.62), (0.95, 0.82)],
            ],
            false,
        ),
        "Movie" => (
            vec![
                vec![(0.0, 0.3), (0.7, 0.3), (0.7, 0.7), (0.0, 0.7)],
                vec![(0.7, 0.45), (1.0, 0.3), (1.0, 0.7), (0.7, 0.55)],
            ],
            false,
        ),
        _ => return None,
    })
}

/// Action buttons: a box with a picture drawn in its line.
fn buttons(name: &str, w: f64, h: f64) -> Option<Vec<Outline>> {
    let kind = name.strip_prefix("actionButton")?;
    let (figures, mirrored) = button_picture(kind)?;
    // The picture's square, in the middle.
    let side = w.min(h) * 0.75;
    let (left, top) = ((w - side) / 2.0, (h - side) / 2.0);
    let place = |x: f64, y: f64| {
        let x = if mirrored { 1.0 - x } else { x };
        (left + x * side, top + y * side)
    };
    let mut outlines = vec![solid(closed(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]))];
    for figure in figures {
        let points: Vec<(f64, f64)> = figure.iter().map(|(x, y)| place(*x, *y)).collect();
        outlines.push(edge(closed(&points)));
    }
    let circle = |x: f64, y: f64, radius: f64| {
        let (cx, cy) = place(x, y);
        let radius = radius * side;
        edge(ellipse(
            cx - radius,
            cy - radius,
            2.0 * radius,
            2.0 * radius,
            true,
        ))
    };
    let stem = |x0: f64, y0: f64, x1: f64, y1: f64| {
        edge(closed(&[
            place(x0, y0),
            place(x1, y0),
            place(x1, y1),
            place(x0, y1),
        ]))
    };
    match kind {
        "Help" => {
            // A question mark: a hook, a stem and a dot.
            let (outer, inner) = (0.3 * side, 0.16 * side);
            let (x, y) = place(0.2, 0.32);
            let mut pen = Pen::start(x, y);
            pen.arc(outer, outer, PI, 1.5 * PI);
            let (x, y) = place(0.5, 0.48);
            pen.to(x, y).arc(inner, inner, FRAC_PI_2, -1.5 * PI).close();
            outlines.push(edge(pen.done()));
            outlines.push(stem(0.43, 0.55, 0.57, 0.75));
            outlines.push(circle(0.5, 0.9, 0.08));
        }
        "Information" => {
            outlines.push(circle(0.5, 0.5, 0.5));
            outlines.push(circle(0.5, 0.25, 0.07));
            outlines.push(stem(0.43, 0.4, 0.57, 0.8));
        }
        _ => {}
    }
    Some(outlines)
}

/// Marks at a box's four corners, and a box crossed by lines.
fn tabs(name: &str, w: f64, h: f64) -> Option<Vec<Outline>> {
    let short = w.min(h);
    let corners = [
        (0.0, 0.0, 1.0, 1.0),
        (w, 0.0, -1.0, 1.0),
        (w, h, -1.0, -1.0),
        (0.0, h, 1.0, -1.0),
    ];
    let frame = || closed(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]);
    let line = |from: (f64, f64), to: (f64, f64)| {
        edge(vec![
            Segment::Move(from.0, from.1),
            Segment::Line(to.0, to.1),
        ])
    };
    let (cx, cy) = (w / 2.0, h / 2.0);
    Some(match name {
        "cornerTabs" | "squareTabs" | "plaqueTabs" => {
            let size = short * if name == "cornerTabs" { 0.141_4 } else { 0.1 };
            corners
                .iter()
                .map(|&(x, y, across, down)| {
                    let (far_x, far_y) = (x + across * size, y + down * size);
                    solid(match name {
                        "cornerTabs" => closed(&[(x, y), (far_x, y), (x, far_y)]),
                        "squareTabs" => closed(&[(x, y), (far_x, y), (far_x, far_y), (x, far_y)]),
                        _ => {
                            let mut pen = Pen::start(x, y);
                            pen.to(far_x, y).corner(x, far_y, false).close();
                            pen.done()
                        }
                    })
                })
                .collect()
        }
        "chartX" => vec![
            solid(frame()),
            line((0.0, 0.0), (w, h)),
            line((w, 0.0), (0.0, h)),
        ],
        "chartPlus" => vec![
            solid(frame()),
            line((cx, 0.0), (cx, h)),
            line((0.0, cy), (w, cy)),
        ],
        "chartStar" => vec![
            solid(frame()),
            line((0.0, 0.0), (w, h)),
            line((w, 0.0), (0.0, h)),
            line((cx, 0.0), (cx, h)),
        ],
        _ => return None,
    })
}

/// A wheel with `teeth` round it.
fn gear(w: f64, h: f64, teeth: u32, deep: f64) -> Vec<Segment> {
    let pitch = TAU / f64::from(teeth);
    let (rx, ry) = (w / 2.0, h / 2.0);
    let at = |out: f64, turn: f64| (rx + rx * out * turn.cos(), ry + ry * out * turn.sin());
    let root = 1.0 - deep;
    let mut points = Vec::new();
    for tooth in 0..teeth {
        // The first tooth points up.
        let middle = -FRAC_PI_2 + pitch * f64::from(tooth);
        points.extend([
            at(root, middle - pitch * 0.3),
            at(1.0, middle - pitch * 0.17),
            at(1.0, middle + pitch * 0.17),
            at(root, middle + pitch * 0.3),
            at(root, middle + pitch * 0.5),
        ]);
    }
    closed(&points)
}

/// A pair of braces, a longer curved connector, and the rest.
fn others(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let short = w.min(h);
    let quarter = FRAC_PI_2;
    Some(match name {
        "bracePair" => {
            let r = (short * adj("adj", 8_333.0)).clamp(0.0, short / 4.0);
            let mut pen = Pen::start(2.0 * r, h);
            pen.arc(r, r, quarter, quarter).to(r, h / 2.0 + r);
            pen.arc(r, r, 0.0, -quarter);
            pen.arc(r, r, quarter, -quarter).to(r, r);
            pen.arc(r, r, PI, quarter);
            pen.move_to(w - 2.0 * r, 0.0);
            pen.arc(r, r, 3.0 * quarter, quarter).to(w - r, h / 2.0 - r);
            pen.arc(r, r, PI, -quarter);
            pen.arc(r, r, 3.0 * quarter, -quarter).to(w - r, h - r);
            pen.arc(r, r, 0.0, quarter);
            vec![body(rounded(w, h, [r; 4])), edge(pen.done())]
        }
        "curvedConnector5" => {
            let (x3, x6) = (w * adj("adj1", 50_000.0), w * adj("adj3", 50_000.0));
            let y4 = h * adj("adj2", 50_000.0);
            let (middle, y7) = (f64::midpoint(x3, x6), f64::midpoint(y4, h));
            let mut pen = Pen::start(0.0, 0.0);
            pen.cubic([x3 / 2.0, 0.0, x3, y4 / 4.0, x3, y4 / 2.0])
                .cubic([x3, y4 * 0.75, f64::midpoint(x3, middle), y4, middle, y4])
                .cubic([
                    f64::midpoint(middle, x6),
                    y4,
                    x6,
                    f64::midpoint(y4, y7),
                    x6,
                    y7,
                ])
                .cubic([x6, f64::midpoint(y7, h), f64::midpoint(x6, w), h, w, h]);
            vec![edge(pen.done())]
        }
        "gear6" => vec![solid(gear(w, h, 6, 0.25))],
        "gear9" => vec![solid(gear(w, h, 9, 0.2))],
        "funnel" => {
            let rim = h / 4.0;
            let (spout, low) = (w * 0.08, h * 0.92);
            let mut pen = Pen::start(0.0, rim);
            pen.arc(w / 2.0, rim, PI, PI).to(w / 2.0 + spout, low);
            pen.arc(spout, h - low, 0.0, PI).close();
            vec![
                solid(pen.done()),
                edge(ellipse(w * 0.05, rim * 0.3, w * 0.9, rim * 1.4, true)),
            ]
        }
        "flowChartMultidocument" => {
            // Three pages, each a little down and to the left of the one
            // behind it.
            let (wide, tall) = (w * 0.86, h * 0.83);
            let page = super::preset("flowChartDocument", wide, tall, &[])?;
            [(w * 0.14, 0.0), (w * 0.07, h * 0.085), (0.0, h * 0.17)]
                .iter()
                .flat_map(|&(across, down)| {
                    page.iter().map(move |outline| Outline {
                        segments: moved(&outline.segments, |x, y| (x + across, y + down)),
                        ..outline.clone()
                    })
                })
                .collect()
        }
        "flowChartMagneticTape" => vec![
            solid(closed(&[
                (w / 2.0, h),
                (w, h),
                (w, h * 0.85),
                (w * 0.8, h * 0.85),
            ])),
            solid(ellipse(0.0, 0.0, w, h, true)),
        ],
        "mathNotEqual" => {
            let thick = h * adj("adj1", 23_520.0).clamp(0.0, 0.5);
            let gap = h * adj("adj3", 11_760.0).max(0.0) / 2.0;
            let (cx, cy) = (w / 2.0, h / 2.0);
            let (left, right) = (w * 0.132_5, w * 0.867_5);
            let bar = |top: f64, bottom: f64| {
                solid(closed(&[
                    (left, top),
                    (right, top),
                    (right, bottom),
                    (left, bottom),
                ]))
            };
            // The stroke through them leans as far as its angle says.
            let lean = cy / angle(adj("adj2", 6_600_000.0)).tan().abs().max(0.2);
            let half = thick * 0.4;
            vec![
                bar(cy - gap - thick, cy - gap),
                bar(cy + gap, cy + gap + thick),
                solid(closed(&[
                    (cx + lean - half, 0.0),
                    (cx + lean + half, 0.0),
                    (cx - lean + half, h),
                    (cx - lean - half, h),
                ])),
            ]
        }
        _ => return None,
    })
}
