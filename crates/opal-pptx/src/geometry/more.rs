//! The less common preset shapes: connectors, more arrows, cut corners,
//! parts of circles, solids, brackets, callouts, flow chart symbols and
//! the signs of arithmetic.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::{Outline, Pen, Segment, closed, ellipse, rounded, star};

/// A shape's adjustment by name, as a fraction, or the value given when
/// the file has none.
pub(super) type Adjust<'a> = &'a dyn Fn(&str, f64) -> f64;

/// An outline that is filled and has the shape's line.
pub(super) fn solid(segments: Vec<Segment>) -> Outline {
    Outline {
        segments,
        filled: true,
        stroked: true,
    }
}

/// An outline that only has the shape's line.
pub(super) fn edge(segments: Vec<Segment>) -> Outline {
    Outline {
        segments,
        filled: false,
        stroked: true,
    }
}

/// An outline that is only filled.
pub(super) fn body(segments: Vec<Segment>) -> Outline {
    Outline {
        segments,
        filled: true,
        stroked: false,
    }
}

/// A line from one point to another.
fn stroke(from: (f64, f64), to: (f64, f64)) -> Outline {
    edge(vec![
        Segment::Move(from.0, from.1),
        Segment::Line(to.0, to.1),
    ])
}

/// A closed figure through `points`, which are on a grid `across` by
/// `down` stretched over the shape.
pub(super) fn grid(points: &[(f64, f64)], across: f64, down: f64, w: f64, h: f64) -> Vec<Segment> {
    let points: Vec<(f64, f64)> = points
        .iter()
        .map(|(x, y)| (x * w / across, y * h / down))
        .collect();
    closed(&points)
}

/// An adjustment that is an angle (the file counts them in 60,000ths of
/// a degree), in radians.
pub(super) fn angle(adjustment: f64) -> f64 {
    (adjustment * 100_000.0 / 60_000.0).to_radians()
}

/// How far from an ellipse's centre its edge is, at an angle as the eye
/// sees it.
fn on(rx: f64, ry: f64, angle: f64) -> (f64, f64) {
    let parameter = (rx * angle.sin()).atan2(ry * angle.cos());
    (rx * parameter.cos(), ry * parameter.sin())
}

/// A curve by one control point, from where the pen is.
pub(super) fn quad(pen: &mut Pen, control: (f64, f64), to: (f64, f64)) {
    let (fx, fy) = pen.at;
    pen.cubic([
        fx + (control.0 - fx) * 2.0 / 3.0,
        fy + (control.1 - fy) * 2.0 / 3.0,
        to.0 + (control.0 - to.0) * 2.0 / 3.0,
        to.1 + (control.1 - to.1) * 2.0 / 3.0,
        to.0,
        to.1,
    ]);
}

/// A regular polygon of `corners`, the first at the angle `turn`,
/// stretched to fill the shape.
fn polygon(w: f64, h: f64, corners: u32, turn: f64) -> Vec<Segment> {
    let round: Vec<(f64, f64)> = (0..corners)
        .map(|at| (TAU * f64::from(at) / f64::from(corners) + turn).sin_cos())
        .map(|(sin, cos)| (cos, sin))
        .collect();
    let least = |pick: fn(&(f64, f64)) -> f64| round.iter().map(pick).fold(f64::MAX, f64::min);
    let most = |pick: fn(&(f64, f64)) -> f64| round.iter().map(pick).fold(f64::MIN, f64::max);
    let (left, right) = (least(|point| point.0), most(|point| point.0));
    let (top, bottom) = (least(|point| point.1), most(|point| point.1));
    let points: Vec<(f64, f64)> = round
        .iter()
        .map(|(x, y)| {
            (
                (x - left) / (right - left) * w,
                (y - top) / (bottom - top) * h,
            )
        })
        .collect();
    closed(&points)
}

/// The outlines of the preset shape `name`, if it is one of these.
pub(super) fn preset(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    connectors(name, w, h, adj)
        .or_else(|| arrows(name, w, h, adj))
        .or_else(|| corners(name, w, h, adj))
        .or_else(|| rounds(name, w, h, adj))
        .or_else(|| curves(name, w, h, adj))
        .or_else(|| solids(name, w, h, adj))
        .or_else(|| many_sided(name, w, h, adj))
        .or_else(|| brackets(name, w, h, adj))
        .or_else(|| callouts(name, w, h, adj))
        .or_else(|| flow_chart(name, w, h))
        .or_else(|| flow_chart_rounded(name, w, h))
        .or_else(|| signs(name, w, h, adj))
        .or_else(|| super::rare::preset(name, w, h, adj))
}

/// Lines that join shapes, from the top left corner to the bottom right.
fn connectors(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let half = |name: &str| adj(name, 50_000.0);
    let mut pen = Pen::start(0.0, 0.0);
    match name {
        "bentConnector2" => {
            pen.to(w, 0.0).to(w, h);
        }
        "bentConnector3" => {
            let x = w * half("adj1");
            pen.to(x, 0.0).to(x, h).to(w, h);
        }
        "bentConnector4" => {
            let (x, y) = (w * half("adj1"), h * half("adj2"));
            pen.to(x, 0.0).to(x, y).to(w, y).to(w, h);
        }
        "bentConnector5" => {
            let (x1, y, x2) = (w * half("adj1"), h * half("adj2"), w * half("adj3"));
            pen.to(x1, 0.0).to(x1, y).to(x2, y).to(x2, h).to(w, h);
        }
        "curvedConnector2" => {
            pen.cubic([w / 2.0, 0.0, w, h / 2.0, w, h]);
        }
        "curvedConnector3" => {
            let x = w * half("adj1");
            pen.cubic([x / 2.0, 0.0, x, h / 4.0, x, h / 2.0]).cubic([
                x,
                h * 0.75,
                f64::midpoint(w, x),
                h,
                w,
                h,
            ]);
        }
        "curvedConnector4" => {
            let (x2, y4) = (w * half("adj1"), h * half("adj2"));
            let x3 = f64::midpoint(w, x2);
            let (y1, y5) = (y4 / 2.0, f64::midpoint(h, y4));
            pen.cubic([x2 / 2.0, 0.0, x2, y1 / 2.0, x2, y1])
                .cubic([x2, f64::midpoint(y1, y4), f64::midpoint(x2, x3), y4, x3, y4])
                .cubic([f64::midpoint(x3, w), y4, w, y5, w, h]);
        }
        _ => return None,
    }
    Some(vec![edge(pen.done())])
}

/// Arrows with more than one head, or a notch or stripes at the tail.
fn arrows(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let short = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    Some(match name {
        "leftRightArrow" => {
            let shaft = h * adj("adj1", 50_000.0).clamp(0.0, 1.0) / 2.0;
            let head = (short * adj("adj2", 50_000.0)).clamp(0.0, cx);
            vec![solid(closed(&[
                (0.0, cy),
                (head, 0.0),
                (head, cy - shaft),
                (w - head, cy - shaft),
                (w - head, 0.0),
                (w, cy),
                (w - head, h),
                (w - head, cy + shaft),
                (head, cy + shaft),
                (head, h),
            ]))]
        }
        "upDownArrow" => {
            let shaft = w * adj("adj1", 50_000.0).clamp(0.0, 1.0) / 2.0;
            let head = (short * adj("adj2", 50_000.0)).clamp(0.0, cy);
            vec![solid(closed(&[
                (cx, 0.0),
                (w, head),
                (cx + shaft, head),
                (cx + shaft, h - head),
                (w, h - head),
                (cx, h),
                (0.0, h - head),
                (cx - shaft, h - head),
                (cx - shaft, head),
                (0.0, head),
            ]))]
        }
        "notchedRightArrow" | "stripedRightArrow" => {
            let shaft = h * adj("adj1", 50_000.0).clamp(0.0, 1.0) / 2.0;
            let head = (short * adj("adj2", 50_000.0)).clamp(0.0, w);
            let neck = w - head;
            let striped = name == "stripedRightArrow";
            let tail = if striped { short * 5.0 / 32.0 } else { 0.0 };
            let mut points = vec![
                (tail, cy - shaft),
                (neck, cy - shaft),
                (neck, 0.0),
                (w, cy),
                (neck, h),
                (neck, cy + shaft),
                (tail, cy + shaft),
            ];
            if !striped && cy > 0.0 {
                points.push((shaft * head / cy, cy));
            }
            let mut outlines = Vec::new();
            if striped {
                for (from, to) in [(0.0, short / 32.0), (short / 16.0, short / 8.0)] {
                    outlines.push(solid(closed(&[
                        (from, cy - shaft),
                        (to, cy - shaft),
                        (to, cy + shaft),
                        (from, cy + shaft),
                    ])));
                }
            }
            outlines.push(solid(closed(&points)));
            outlines
        }
        "quadArrow" => vec![solid(four_way(w, h, adj))],
        _ => return None,
    })
}

/// An arrow with four heads, one to each side.
fn four_way(w: f64, h: f64, adj: Adjust<'_>) -> Vec<Segment> {
    let short = w.min(h);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let shaft = short * adj("adj1", 22_500.0).clamp(0.0, 0.5) / 2.0;
    let wide = short * adj("adj2", 22_500.0).clamp(0.0, 0.5);
    let head = short * adj("adj3", 22_500.0).clamp(0.0, 0.5);
    let (left, right) = (head, w - head);
    let (top, bottom) = (head, h - head);
    let points = [
        (0.0, cy),
        (left, cy - wide),
        (left, cy - shaft),
        (cx - shaft, cy - shaft),
        (cx - shaft, top),
        (cx - wide, top),
        (cx, 0.0),
        (cx + wide, top),
        (cx + shaft, top),
        (cx + shaft, cy - shaft),
        (right, cy - shaft),
        (right, cy - wide),
        (w, cy),
        (right, cy + wide),
        (right, cy + shaft),
        (cx + shaft, cy + shaft),
        (cx + shaft, bottom),
        (cx + wide, bottom),
        (cx, h),
        (cx - wide, bottom),
        (cx - shaft, bottom),
        (cx - shaft, cy + shaft),
        (left, cy + shaft),
        (left, cy + wide),
    ];
    closed(&points)
}

/// Rectangles with corners cut off or folded, and the plaque.
fn corners(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let short = w.min(h);
    let cut = |name: &str, usual: f64| short * adj(name, usual).clamp(0.0, 0.5);
    // A rectangle less a straight cut at each corner, clockwise from
    // the top left.
    let snipped = |[a, b, c, d]: [f64; 4]| {
        closed(&[
            (a, 0.0),
            (w - b, 0.0),
            (w, b),
            (w, h - c),
            (w - c, h),
            (d, h),
            (0.0, h - d),
            (0.0, a),
        ])
    };
    Some(match name {
        "snip1Rect" => vec![solid(snipped([0.0, cut("adj", 16_667.0), 0.0, 0.0]))],
        "snip2SameRect" => {
            let (top, bottom) = (cut("adj1", 16_667.0), cut("adj2", 0.0));
            vec![solid(snipped([top, top, bottom, bottom]))]
        }
        "snip2DiagRect" => {
            let (first, second) = (cut("adj1", 0.0), cut("adj2", 16_667.0));
            vec![solid(snipped([first, second, first, second]))]
        }
        "snipRoundRect" => {
            let (round, snip) = (cut("adj1", 16_667.0), cut("adj2", 16_667.0));
            let mut pen = Pen::start(round, 0.0);
            pen.to(w - snip, 0.0).to(w, snip).to(w, h).to(0.0, h);
            pen.to(0.0, round).corner(round, 0.0, false).close();
            vec![solid(pen.done())]
        }
        "plaque" => {
            let r = cut("adj", 16_667.0);
            let mut pen = Pen::start(0.0, r);
            pen.corner(r, 0.0, true).to(w - r, 0.0);
            pen.corner(w, r, false).to(w, h - r);
            pen.corner(w - r, h, true).to(r, h);
            pen.corner(0.0, h - r, false).close();
            vec![solid(pen.done())]
        }
        "foldedCorner" => {
            let fold = cut("adj", 16_667.0);
            let tuck = fold / 5.0;
            vec![
                solid(closed(&[
                    (0.0, 0.0),
                    (w, 0.0),
                    (w, h - fold),
                    (w - fold, h),
                    (0.0, h),
                ])),
                edge(vec![
                    Segment::Move(w - fold, h),
                    Segment::Line(w - fold + tuck, h - fold + tuck),
                    Segment::Line(w, h - fold),
                ]),
            ]
        }
        _ => return None,
    })
}

/// Parts of an ellipse: slices, arcs and rings.
fn rounds(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let (rx, ry) = (w / 2.0, h / 2.0);
    let (usual_from, usual_to) = match name {
        "pie" => (0.0, 16_200_000.0),
        "chord" => (2_700_000.0, 16_200_000.0),
        "arc" => (16_200_000.0, 0.0),
        "blockArc" => (10_800_000.0, 0.0),
        _ => return None,
    };
    let from = angle(adj("adj1", usual_from));
    let mut sweep = (angle(adj("adj2", usual_to)) - from).rem_euclid(TAU);
    if sweep == 0.0 {
        sweep = TAU;
    }
    let (x, y) = on(rx, ry, from);
    let mut pen = Pen::start(rx + x, ry + y);
    pen.arc(rx, ry, from, sweep);
    Some(match name {
        "pie" => {
            pen.to(rx, ry).close();
            vec![solid(pen.done())]
        }
        "chord" => {
            pen.close();
            vec![solid(pen.done())]
        }
        "arc" => {
            // Filled as a slice, but only its curve has the line.
            let open = pen.done();
            let mut slice = open.clone();
            slice.extend([Segment::Line(rx, ry), Segment::Close]);
            vec![body(slice), edge(open)]
        }
        _ => {
            let thick = w.min(h) * adj("adj3", 25_000.0).clamp(0.0, 0.5);
            let (inner_x, inner_y) = (rx - thick, ry - thick);
            let (x, y) = on(inner_x, inner_y, from + sweep);
            pen.to(rx + x, ry + y);
            pen.arc(inner_x, inner_y, from + sweep, -sweep).close();
            vec![solid(pen.done())]
        }
    })
}

/// Shapes made of curves: the teardrop, heart and moon.
fn curves(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let (cx, cy) = (w / 2.0, h / 2.0);
    let mut pen = match name {
        "teardrop" => {
            // The point reaches the corner of the box when the
            // adjustment is one.
            let reach = adj("adj", 100_000.0).clamp(0.0, 2.0);
            let (tip_x, tip_y) = (cx + cx * reach, cy - cy * reach);
            let mut pen = Pen::start(0.0, cy);
            pen.arc(cx, cy, PI, FRAC_PI_2);
            quad(&mut pen, (f64::midpoint(cx, tip_x), 0.0), (tip_x, tip_y));
            quad(&mut pen, (w, f64::midpoint(cy, tip_y)), (w, cy));
            pen.arc(cx, cy, 0.0, PI);
            pen
        }
        "heart" => {
            let (far, near, top) = (w * 49.0 / 48.0, w * 10.0 / 48.0, -h / 3.0);
            let mut pen = Pen::start(cx, h / 4.0);
            pen.cubic([cx + near, top, cx + far, h / 4.0, cx, h]);
            pen.cubic([cx - far, h / 4.0, cx - near, top, cx, h / 4.0]);
            pen
        }
        "moon" => {
            let inner = w * adj("adj", 50_000.0).clamp(0.0, 0.875);
            let mut pen = Pen::start(w, h);
            pen.arc(w, cy, FRAC_PI_2, PI);
            pen.arc(w - inner, cy, 3.0 * FRAC_PI_2, -PI);
            pen
        }
        _ => return None,
    };
    pen.close();
    Some(vec![solid(pen.done())])
}

/// Solid things seen from a little above: the can, cube and bevel; and
/// the lightning bolt.
fn solids(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let short = w.min(h);
    Some(match name {
        "can" | "flowChartMagneticDisk" => {
            let lid = if name == "can" {
                short * adj("adj", 25_000.0).clamp(0.0, 0.5) / 2.0
            } else {
                h / 6.0
            };
            let mut pen = Pen::start(0.0, lid);
            pen.arc(w / 2.0, lid, PI, PI).to(w, h - lid);
            pen.arc(w / 2.0, lid, 0.0, PI).close();
            let side = pen.done();
            let mut pen = Pen::start(0.0, lid);
            pen.arc(w / 2.0, lid, PI, -PI);
            vec![solid(side), edge(pen.done())]
        }
        "cube" => {
            let deep = short * adj("adj", 25_000.0).clamp(0.0, 1.0);
            vec![
                solid(closed(&[
                    (0.0, deep),
                    (deep, 0.0),
                    (w, 0.0),
                    (w, h - deep),
                    (w - deep, h),
                    (0.0, h),
                ])),
                edge(vec![
                    Segment::Move(0.0, deep),
                    Segment::Line(w - deep, deep),
                    Segment::Line(w, 0.0),
                ]),
                stroke((w - deep, deep), (w - deep, h)),
            ]
        }
        "bevel" => {
            let rim = short * adj("adj", 12_500.0).clamp(0.0, 0.5);
            vec![
                solid(closed(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)])),
                edge(closed(&[
                    (rim, rim),
                    (w - rim, rim),
                    (w - rim, h - rim),
                    (rim, h - rim),
                ])),
                stroke((0.0, 0.0), (rim, rim)),
                stroke((w, 0.0), (w - rim, rim)),
                stroke((w, h), (w - rim, h - rim)),
                stroke((0.0, h), (rim, h - rim)),
            ]
        }
        "lightningBolt" => vec![solid(grid(
            &[
                (8_472.0, 0.0),
                (12_860.0, 6_080.0),
                (11_050.0, 6_797.0),
                (16_577.0, 12_007.0),
                (14_767.0, 12_877.0),
                (21_600.0, 21_600.0),
                (10_012.0, 14_915.0),
                (12_222.0, 13_987.0),
                (5_022.0, 9_705.0),
                (7_602.0, 8_382.0),
                (0.0, 3_890.0),
            ],
            21_600.0,
            21_600.0,
            w,
            h,
        ))],
        _ => return None,
    })
}

/// Polygons and stars with more sides and points.
fn many_sided(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let pointed = |points: u32, usual: f64| star(w, h, points * 2, adj("adj", usual) * 2.0);
    Some(vec![solid(match name {
        "heptagon" => polygon(w, h, 7, -FRAC_PI_2),
        "decagon" => polygon(w, h, 10, 0.0),
        "dodecagon" => polygon(w, h, 12, PI / 12.0),
        "star7" => pointed(7, 34_601.0),
        "star10" => pointed(10, 42_533.0),
        "star12" => pointed(12, 37_500.0),
        "star16" => pointed(16, 37_500.0),
        "star24" => pointed(24, 37_500.0),
        "star32" => pointed(32, 37_500.0),
        _ => return None,
    })])
}

/// Brackets and braces, which are lines with nothing between them.
fn brackets(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let short = w.min(h);
    let quarter = FRAC_PI_2;
    let mut pen;
    match name {
        "leftBracket" | "rightBracket" => {
            let turn = (short * adj("adj", 8_333.0)).clamp(0.0, h / 2.0);
            if name == "leftBracket" {
                pen = Pen::start(w, h);
                pen.arc(w, turn, quarter, quarter).to(0.0, turn);
                pen.arc(w, turn, PI, quarter);
            } else {
                pen = Pen::start(0.0, 0.0);
                pen.arc(w, turn, 3.0 * quarter, quarter).to(w, h - turn);
                pen.arc(w, turn, 0.0, quarter);
            }
        }
        "leftBrace" | "rightBrace" => {
            let turn = (short * adj("adj1", 8_333.0)).clamp(0.0, h / 4.0);
            let point = (h * adj("adj2", 50_000.0)).clamp(2.0 * turn, h - 2.0 * turn);
            let rx = w / 2.0;
            if name == "leftBrace" {
                pen = Pen::start(w, h);
                pen.arc(rx, turn, quarter, quarter).to(rx, point + turn);
                pen.arc(rx, turn, 0.0, -quarter);
                pen.arc(rx, turn, quarter, -quarter).to(rx, turn);
                pen.arc(rx, turn, PI, quarter);
            } else {
                pen = Pen::start(0.0, 0.0);
                pen.arc(rx, turn, 3.0 * quarter, quarter)
                    .to(rx, point - turn);
                pen.arc(rx, turn, PI, -quarter);
                pen.arc(rx, turn, 3.0 * quarter, -quarter).to(rx, h - turn);
                pen.arc(rx, turn, 0.0, quarter);
            }
        }
        "bracketPair" => {
            let r = short * adj("adj", 16_667.0).clamp(0.0, 0.5);
            pen = Pen::start(r, h);
            pen.arc(r, r, quarter, quarter).to(0.0, r);
            pen.arc(r, r, PI, quarter);
            pen.move_to(w - r, 0.0);
            pen.arc(r, r, 3.0 * quarter, quarter).to(w, h - r);
            pen.arc(r, r, 0.0, quarter);
            return Some(vec![body(rounded(w, h, [r; 4])), edge(pen.done())]);
        }
        _ => return None,
    }
    let open = pen.done();
    let mut inside = open.clone();
    inside.push(Segment::Close);
    Some(vec![body(inside), edge(open)])
}

/// A rectangle, its corners rounded by `radius`, with a tail from one
/// side out to `tip`.
fn tailed(w: f64, h: f64, radius: f64, tip: (f64, f64)) -> Vec<Segment> {
    let (dx, dy) = (tip.0 - w / 2.0, tip.1 - h / 2.0);
    // The tail leaves by the top or bottom when it points more up or
    // down than across, in the shape's own proportions.
    let upright = dy.abs() * w > dx.abs() * h;
    let twelfths = |positive: bool, length: f64| {
        if positive {
            (length * 7.0 / 12.0, length * 10.0 / 12.0)
        } else {
            (length * 2.0 / 12.0, length * 5.0 / 12.0)
        }
    };
    let (x1, x2) = twelfths(dx > 0.0, w);
    let (y1, y2) = twelfths(dy > 0.0, h);
    let r = radius;
    let mut pen = Pen::start(r, 0.0);
    if upright && dy <= 0.0 {
        pen.to(x1, 0.0).to(tip.0, tip.1).to(x2, 0.0);
    }
    pen.to(w - r, 0.0);
    if r > 0.0 {
        pen.corner(w, r, true);
    }
    if !upright && dx > 0.0 {
        pen.to(w, y1).to(tip.0, tip.1).to(w, y2);
    }
    pen.to(w, h - r);
    if r > 0.0 {
        pen.corner(w - r, h, false);
    }
    if upright && dy > 0.0 {
        pen.to(x2, h).to(tip.0, tip.1).to(x1, h);
    }
    pen.to(r, h);
    if r > 0.0 {
        pen.corner(0.0, h - r, true);
    }
    if !upright && dx <= 0.0 {
        pen.to(0.0, y2).to(tip.0, tip.1).to(0.0, y1);
    }
    pen.to(0.0, r);
    if r > 0.0 {
        pen.corner(r, 0.0, false);
    }
    pen.close();
    pen.done()
}

/// Speech bubbles, and boxes with a line out to what they are about.
fn callouts(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let tip = || {
        (
            w / 2.0 + w * adj("adj1", -20_833.0),
            h / 2.0 + h * adj("adj2", 62_500.0),
        )
    };
    let rectangle = || closed(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]);
    Some(match name {
        "wedgeRectCallout" => vec![solid(tailed(w, h, 0.0, tip()))],
        "wedgeRoundRectCallout" => {
            let radius = w.min(h) * adj("adj3", 16_667.0).clamp(0.0, 0.5);
            vec![solid(tailed(w, h, radius, tip()))]
        }
        "wedgeEllipseCallout" => {
            let (rx, ry) = (w / 2.0, h / 2.0);
            let tip = tip();
            let toward = (tip.1 - ry).atan2(tip.0 - rx);
            let gap = 11.0_f64.to_radians();
            let (x, y) = on(rx, ry, toward + gap);
            let mut pen = Pen::start(tip.0, tip.1);
            pen.to(rx + x, ry + y);
            pen.arc(rx, ry, toward + gap, TAU - 2.0 * gap).close();
            vec![solid(pen.done())]
        }
        "borderCallout1"
        | "callout1"
        | "accentCallout1"
        | "accentBorderCallout1"
        | "borderCallout2"
        | "callout2"
        | "accentCallout2"
        | "accentBorderCallout2" => {
            // The line's points, each how far down then how far across.
            let usual: &[f64] = if name.ends_with('1') {
                &[18_750.0, -8_333.0, 112_500.0, -38_333.0]
            } else {
                &[
                    18_750.0, -8_333.0, 18_750.0, -16_667.0, 112_500.0, -46_667.0,
                ]
            };
            let value = |at: usize| adj(&format!("adj{}", at + 1), usual[at]);
            let mut line = Pen::default();
            for point in 0..usual.len() / 2 {
                line.to(w * value(point * 2 + 1), h * value(point * 2));
            }
            let box_outline = if name.contains("order") {
                solid(rectangle())
            } else {
                body(rectangle())
            };
            let mut outlines = vec![box_outline, edge(line.done())];
            if name.starts_with("accent") {
                let x = w * value(1);
                outlines.push(stroke((x, 0.0), (x, h)));
            }
            outlines
        }
        _ => return None,
    })
}

/// Flow chart symbols with straight sides.
fn flow_chart(name: &str, w: f64, h: f64) -> Option<Vec<Outline>> {
    let rectangle = || closed(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]);
    let figure = |points: &[(f64, f64)], across: f64, down: f64| {
        Some(vec![solid(grid(points, across, down, w, h))])
    };
    match name {
        "flowChartInputOutput" => {
            figure(&[(1.0, 0.0), (5.0, 0.0), (4.0, 5.0), (0.0, 5.0)], 5.0, 5.0)
        }
        "flowChartPreparation" => figure(
            &[
                (0.0, 5.0),
                (2.0, 0.0),
                (8.0, 0.0),
                (10.0, 5.0),
                (8.0, 10.0),
                (2.0, 10.0),
            ],
            10.0,
            10.0,
        ),
        "flowChartManualInput" => {
            figure(&[(0.0, 1.0), (5.0, 0.0), (5.0, 5.0), (0.0, 5.0)], 5.0, 5.0)
        }
        "flowChartManualOperation" => {
            figure(&[(0.0, 0.0), (5.0, 0.0), (4.0, 5.0), (1.0, 5.0)], 5.0, 5.0)
        }
        "flowChartOffpageConnector" => figure(
            &[
                (0.0, 0.0),
                (10.0, 0.0),
                (10.0, 8.0),
                (5.0, 10.0),
                (0.0, 8.0),
            ],
            10.0,
            10.0,
        ),
        "flowChartPunchedCard" => figure(
            &[(0.0, 1.0), (1.0, 0.0), (5.0, 0.0), (5.0, 5.0), (0.0, 5.0)],
            5.0,
            5.0,
        ),
        "flowChartCollate" => figure(
            &[
                (0.0, 0.0),
                (2.0, 0.0),
                (1.0, 1.0),
                (2.0, 2.0),
                (0.0, 2.0),
                (1.0, 1.0),
            ],
            2.0,
            2.0,
        ),
        "flowChartExtract" => figure(&[(0.0, 2.0), (1.0, 0.0), (2.0, 2.0)], 2.0, 2.0),
        "flowChartMerge" => figure(&[(0.0, 0.0), (2.0, 0.0), (1.0, 2.0)], 2.0, 2.0),
        "flowChartSort" => Some(vec![
            solid(grid(
                &[(0.0, 1.0), (1.0, 0.0), (2.0, 1.0), (1.0, 2.0)],
                2.0,
                2.0,
                w,
                h,
            )),
            stroke((0.0, h / 2.0), (w, h / 2.0)),
        ]),
        "flowChartPredefinedProcess" => Some(vec![
            solid(rectangle()),
            stroke((w / 8.0, 0.0), (w / 8.0, h)),
            stroke((w * 7.0 / 8.0, 0.0), (w * 7.0 / 8.0, h)),
        ]),
        "flowChartInternalStorage" => Some(vec![
            solid(rectangle()),
            stroke((w / 8.0, 0.0), (w / 8.0, h)),
            stroke((0.0, h / 8.0), (w, h / 8.0)),
        ]),
        _ => None,
    }
}

/// Flow chart symbols with curved sides.
fn flow_chart_rounded(name: &str, w: f64, h: f64) -> Option<Vec<Outline>> {
    let (rx, ry) = (w / 2.0, h / 2.0);
    let quarter = FRAC_PI_2;
    let mut pen;
    match name {
        "flowChartTerminator" => {
            let end = w * 3_475.0 / 21_600.0;
            pen = Pen::start(end, 0.0);
            pen.to(w - end, 0.0)
                .arc(end, ry, 3.0 * quarter, PI)
                .to(end, h);
            pen.arc(end, ry, quarter, PI);
        }
        "flowChartDocument" => {
            pen = Pen::start(0.0, 0.0);
            pen.to(w, 0.0).to(w, h * 17_322.0 / 21_600.0).cubic([
                rx,
                h * 17_322.0 / 21_600.0,
                rx,
                h * 23_922.0 / 21_600.0,
                0.0,
                h * 20_172.0 / 21_600.0,
            ]);
        }
        "flowChartDelay" => {
            pen = Pen::start(0.0, 0.0);
            pen.to(rx, 0.0).arc(rx, ry, 3.0 * quarter, PI).to(0.0, h);
        }
        "flowChartOnlineStorage" => {
            pen = Pen::start(w / 6.0, 0.0);
            pen.to(w, 0.0).arc(w / 6.0, ry, 3.0 * quarter, -PI);
            pen.to(w / 6.0, h).arc(w / 6.0, ry, quarter, PI);
        }
        "flowChartDisplay" => {
            pen = Pen::start(0.0, ry);
            pen.to(w / 6.0, 0.0).to(w * 5.0 / 6.0, 0.0);
            pen.arc(w / 6.0, ry, 3.0 * quarter, PI).to(w / 6.0, h);
        }
        "flowChartMagneticDrum" => {
            pen = Pen::start(w / 6.0, 0.0);
            pen.to(w * 5.0 / 6.0, 0.0)
                .arc(w / 6.0, ry, 3.0 * quarter, PI);
            pen.to(w / 6.0, h).arc(w / 6.0, ry, quarter, PI).close();
            let side = pen.done();
            let mut pen = Pen::start(w * 5.0 / 6.0, h);
            pen.arc(w / 6.0, ry, quarter, PI);
            return Some(vec![solid(side), edge(pen.done())]);
        }
        "flowChartSummingJunction" | "flowChartOr" => {
            let mut outlines = vec![solid(ellipse(0.0, 0.0, w, h, true))];
            if name == "flowChartOr" {
                outlines.push(stroke((rx, 0.0), (rx, h)));
                outlines.push(stroke((0.0, ry), (w, ry)));
            } else {
                let (x, y) = (rx * 0.5_f64.sqrt(), ry * 0.5_f64.sqrt());
                outlines.push(stroke((rx - x, ry - y), (rx + x, ry + y)));
                outlines.push(stroke((rx + x, ry - y), (rx - x, ry + y)));
            }
            return Some(outlines);
        }
        _ => return None,
    }
    pen.close();
    Some(vec![solid(pen.done())])
}

/// The signs of arithmetic.
fn signs(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let (cx, cy) = (w / 2.0, h / 2.0);
    // How far the signs reach across and down from the middle.
    let (across, down) = (w * 0.367_45, h * 0.367_45);
    let bar = |top: f64, bottom: f64| {
        solid(closed(&[
            (cx - across, top),
            (cx + across, top),
            (cx + across, bottom),
            (cx - across, bottom),
        ]))
    };
    Some(match name {
        "mathPlus" => {
            let half = w.min(h) * adj("adj1", 23_520.0).clamp(0.0, 0.734_9) / 2.0;
            vec![solid(closed(&[
                (cx - across, cy - half),
                (cx - half, cy - half),
                (cx - half, cy - down),
                (cx + half, cy - down),
                (cx + half, cy - half),
                (cx + across, cy - half),
                (cx + across, cy + half),
                (cx + half, cy + half),
                (cx + half, cy + down),
                (cx - half, cy + down),
                (cx - half, cy + half),
                (cx - across, cy + half),
            ]))]
        }
        "mathMinus" => {
            let half = h * adj("adj1", 23_520.0).clamp(0.0, 1.0) / 2.0;
            vec![bar(cy - half, cy + half)]
        }
        "mathEqual" => {
            let thick = h * adj("adj1", 23_520.0).clamp(0.0, 0.367_45);
            let gap = h * adj("adj2", 11_760.0).max(0.0) / 2.0;
            vec![
                bar(cy - gap - thick, cy - gap),
                bar(cy + gap, cy + gap + thick),
            ]
        }
        "mathDivide" => {
            let half = h * adj("adj1", 23_520.0).clamp(0.0, 0.367_45) / 2.0;
            let gap = h * adj("adj2", 5_880.0).max(0.0);
            let dot = w.min(h) * adj("adj3", 11_760.0).clamp(0.0, 0.25);
            let above = cy - half - gap - 2.0 * dot;
            let below = cy + half + gap;
            vec![
                solid(ellipse(cx - dot, above, 2.0 * dot, 2.0 * dot, true)),
                bar(cy - half, cy + half),
                solid(ellipse(cx - dot, below, 2.0 * dot, 2.0 * dot, true)),
            ]
        }
        _ => return None,
    })
}
