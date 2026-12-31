//! Preset shapes seen less often still: bent arrows, callouts with arrows
//! and with lines, waves, scrolls, bursts, a cloud, a sun and a face.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::more::{Adjust, body, edge, grid, quad, solid};
use super::{Outline, Pen, Segment, closed, ellipse};

/// The outlines of the preset shape `name`, if it is one of these.
pub(super) fn preset(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    plain(name, w, h, adj)
        .or_else(|| bent(name, w, h, adj))
        .or_else(|| turning(name, w, h, adj))
        .or_else(|| arrow_callouts(name, w, h, adj))
        .or_else(|| line_callouts(name, w, h, adj))
        .or_else(|| waves(name, w, h, adj))
        .or_else(|| scrolls(name, w, h, adj))
        .or_else(|| bursts(name, w, h))
        .or_else(|| pictures(name, w, h, adj))
        .or_else(|| super::last::preset(name, w, h, adj))
}

/// `segments` with every point moved by `to`.
pub(super) fn moved(segments: &[Segment], to: impl Fn(f64, f64) -> (f64, f64)) -> Vec<Segment> {
    segments
        .iter()
        .map(|segment| match *segment {
            Segment::Move(x, y) => {
                let (x, y) = to(x, y);
                Segment::Move(x, y)
            }
            Segment::Line(x, y) => {
                let (x, y) = to(x, y);
                Segment::Line(x, y)
            }
            Segment::Cubic(points) => {
                let (first, second, end) = (
                    to(points[0], points[1]),
                    to(points[2], points[3]),
                    to(points[4], points[5]),
                );
                Segment::Cubic([first.0, first.1, second.0, second.1, end.0, end.1])
            }
            Segment::Close => Segment::Close,
        })
        .collect()
}

/// Part of the ellipse about `centre`, from one angle of its own turning
/// to another, as curves from where the pen is.
pub(super) fn round(pen: &mut Pen, centre: (f64, f64), radii: (f64, f64), from: f64, to: f64) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pieces = ((to - from).abs() / FRAC_PI_2).ceil().max(1.0) as usize;
    #[allow(clippy::cast_precision_loss)]
    let step = (to - from) / pieces as f64;
    let handle = 4.0 / 3.0 * (step / 4.0).tan();
    let (rx, ry) = radii;
    let mut angle = from;
    for _ in 0..pieces {
        let next = angle + step;
        let (sin0, cos0) = angle.sin_cos();
        let (sin1, cos1) = next.sin_cos();
        pen.cubic([
            centre.0 + rx * (cos0 - handle * sin0),
            centre.1 + ry * (sin0 + handle * cos0),
            centre.0 + rx * (cos1 + handle * sin1),
            centre.1 + ry * (sin1 - handle * cos1),
            centre.0 + rx * cos1,
            centre.1 + ry * sin1,
        ]);
        angle = next;
    }
}

/// Shapes with straight sides, and a quarter of a pie.
fn plain(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let short = w.min(h);
    let points = match name {
        "corner" => {
            let x = (short * adj("adj2", 50_000.0)).clamp(0.0, w);
            let y = h - (short * adj("adj1", 50_000.0)).clamp(0.0, h);
            vec![(0.0, 0.0), (x, 0.0), (x, y), (w, y), (w, h), (0.0, h)]
        }
        "diagStripe" => {
            let part = adj("adj", 50_000.0).clamp(0.0, 1.0);
            vec![(0.0, h * part), (w * part, 0.0), (w, 0.0), (0.0, h)]
        }
        "halfFrame" => {
            let top = (short * adj("adj1", 33_333.0)).clamp(0.0, h);
            let side = (short * adj("adj2", 33_333.0)).clamp(0.0, w);
            vec![
                (0.0, 0.0),
                (w, 0.0),
                (w - top * w / h.max(f64::EPSILON), top),
                (side, top),
                (side, h - side * h / w.max(f64::EPSILON)),
                (0.0, h),
            ]
        }
        "nonIsoscelesTrapezoid" => {
            let left = (short * adj("adj1", 25_000.0)).clamp(0.0, w);
            let right = w - (short * adj("adj2", 25_000.0)).clamp(0.0, w);
            vec![(0.0, h), (left, 0.0), (right, 0.0), (w, h)]
        }
        "flowChartOfflineStorage" => vec![(0.0, 0.0), (w, 0.0), (w / 2.0, h)],
        "lineInv" => {
            return Some(vec![edge(vec![
                Segment::Move(0.0, h),
                Segment::Line(w, 0.0),
            ])]);
        }
        "pieWedge" => {
            let mut pen = Pen::start(0.0, h);
            pen.arc(w, h, PI, FRAC_PI_2).to(w, h).close();
            return Some(vec![solid(pen.done())]);
        }
        "mathMultiply" => return Some(vec![solid(crossed(w, h, adj))]),
        _ => return None,
    };
    Some(vec![solid(closed(&points))])
}

/// A multiplication sign: two bars crossed along the shape's diagonals.
fn crossed(w: f64, h: f64, adj: Adjust<'_>) -> Vec<Segment> {
    let half = w.min(h) * adj("adj1", 23_520.0).clamp(0.0, 0.5) / 2.0;
    let slope = h.atan2(w);
    let reach = (w.hypot(h) * 0.519_65 / 2.0).max(half);
    let centre = (w / 2.0, h / 2.0);
    let arms = [slope, PI - slope, PI + slope, TAU - slope];
    let mut points = Vec::new();
    for (at, arm) in arms.iter().enumerate() {
        let (sin, cos) = arm.sin_cos();
        // The arm's end, then where it meets the next arm.
        points.push((
            centre.0 + cos * reach + sin * half,
            centre.1 + sin * reach - cos * half,
        ));
        points.push((
            centre.0 + cos * reach - sin * half,
            centre.1 + sin * reach + cos * half,
        ));
        let between = (arms[(at + 1) % 4] - arm).rem_euclid(TAU);
        let out = half / (between / 2.0).sin().max(1e-6);
        let (sin, cos) = (arm + between / 2.0).sin_cos();
        points.push((centre.0 + cos * out, centre.1 + sin * out));
    }
    closed(&points)
}

/// Arrows with square bends.
fn bent(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let short = w.min(h);
    let head = adj("adj2", 25_000.0).clamp(0.0, 0.5);
    let stem = adj("adj1", 25_000.0).clamp(0.0, 2.0 * head);
    let third = adj("adj3", 25_000.0).clamp(0.0, 0.5);
    let points = match name {
        "bentUpArrow" => {
            let y1 = short * third;
            let x3 = w - short * head;
            let (x2, x4) = (x3 - short * stem / 2.0, x3 + short * stem / 2.0);
            let y2 = h - short * stem;
            vec![
                (0.0, y2),
                (x2, y2),
                (x2, y1),
                (w - 2.0 * short * head, y1),
                (x3, 0.0),
                (w, y1),
                (x4, y1),
                (x4, h),
                (0.0, h),
            ]
        }
        "leftUpArrow" => {
            let across = 2.0 * short * head;
            let (x2, y2) = (w - across, h - across);
            let (x4, y4) = (w - across / 2.0, h - across / 2.0);
            let x1 = short * third;
            let half = short * stem / 2.0;
            vec![
                (0.0, y4),
                (x1, y2),
                (x1, y4 - half),
                (x4 - half, y4 - half),
                (x4 - half, x1),
                (x2, x1),
                (x4, 0.0),
                (w, x1),
                (x4 + half, x1),
                (x4 + half, y4 + half),
                (x1, y4 + half),
                (x1, h),
            ]
        }
        "leftRightUpArrow" => {
            let middle = w / 2.0;
            let wide = short * head;
            let half = short * stem / 2.0;
            let x1 = short * third.min((1.0 - 2.0 * head) / 2.0);
            let (y2, y4) = (h - 2.0 * wide, h - wide);
            vec![
                (0.0, y4),
                (x1, y2),
                (x1, y4 - half),
                (middle - half, y4 - half),
                (middle - half, x1),
                (middle - wide, x1),
                (middle, 0.0),
                (middle + wide, x1),
                (middle + half, x1),
                (middle + half, y4 - half),
                (w - x1, y4 - half),
                (w - x1, y2),
                (w, y4),
                (w - x1, h),
                (w - x1, y4 + half),
                (x1, y4 + half),
                (x1, h),
            ]
        }
        _ => return None,
    };
    Some(vec![solid(closed(&points))])
}

/// Arrows that turn a rounded corner, or back on themselves.
fn turning(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let short = w.min(h);
    let quarter = FRAC_PI_2;
    let mut pen = Pen::start(0.0, h);
    match name {
        "bentArrow" => {
            let head = short * adj("adj2", 25_000.0).clamp(0.0, 0.5);
            let stem = (short * adj("adj1", 25_000.0)).clamp(0.0, 2.0 * head);
            let beside = head - stem / 2.0;
            let long = short * adj("adj3", 25_000.0).clamp(0.0, 0.5);
            let outer = (short * adj("adj4", 43_750.0))
                .min(w - long)
                .min(h - beside)
                .max(0.0);
            let inner = (outer - stem).max(0.0);
            let (x3, x4) = (stem + inner, w - long);
            let y3 = beside + stem;
            pen.to(0.0, beside + outer).arc(outer, outer, PI, quarter);
            pen.to(x4, beside)
                .to(x4, 0.0)
                .to(w, head)
                .to(x4, y3 + beside)
                .to(x4, y3)
                .to(x3, y3)
                .arc(inner, inner, 3.0 * quarter, -quarter);
            pen.to(stem, h).close();
        }
        "uturnArrow" => {
            let head = short * adj("adj2", 25_000.0).clamp(0.0, 0.25);
            let stem = (short * adj("adj1", 25_000.0)).clamp(0.0, 2.0 * head);
            let beside = head - stem / 2.0;
            let tip = h * adj("adj5", 75_000.0).clamp(0.0, 1.0);
            let neck = tip - (short * adj("adj3", 25_000.0)).clamp(0.0, tip);
            let right = w - beside;
            let outer = (short * adj("adj4", 43_750.0))
                .min(right / 2.0)
                .min(neck)
                .max(0.0);
            let inner = (outer - stem).max(0.0);
            let within = right - stem;
            pen.to(0.0, outer).arc(outer, outer, PI, quarter);
            pen.to(right - outer, 0.0)
                .arc(outer, outer, 3.0 * quarter, quarter);
            pen.to(right, neck)
                .to(w, neck)
                .to(w - head, tip)
                .to(w - 2.0 * head, neck)
                .to(within, neck)
                .to(within, stem + inner)
                .arc(inner, inner, 0.0, -quarter);
            pen.to(stem + inner, stem)
                .arc(inner, inner, 3.0 * quarter, -quarter);
            pen.to(stem, h).close();
        }
        _ => return None,
    }
    Some(vec![solid(pen.done())])
}

/// A box with an arrow out of one side.
fn arrow_callouts(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let sideways = match name {
        "rightArrowCallout" | "leftArrowCallout" => true,
        "upArrowCallout" | "downArrowCallout" => false,
        _ => return None,
    };
    // Drawn pointing right, along the way the arrow goes.
    let (along, across) = if sideways { (w, h) } else { (h, w) };
    let short = w.min(h);
    let middle = across / 2.0;
    let head = (short * adj("adj2", 25_000.0)).clamp(0.0, middle);
    let stem = (short * adj("adj1", 25_000.0) / 2.0).clamp(0.0, head);
    let neck = along - (short * adj("adj3", 25_000.0)).clamp(0.0, along);
    let side = (along * adj("adj4", 64_977.0)).clamp(0.0, neck);
    let points = closed(&[
        (0.0, 0.0),
        (side, 0.0),
        (side, middle - stem),
        (neck, middle - stem),
        (neck, middle - head),
        (along, middle),
        (neck, middle + head),
        (neck, middle + stem),
        (side, middle + stem),
        (side, across),
        (0.0, across),
    ]);
    let turned = match name {
        "rightArrowCallout" => points,
        "leftArrowCallout" => moved(&points, |x, y| (w - x, y)),
        "downArrowCallout" => moved(&points, |x, y| (y, x)),
        _ => moved(&points, |x, y| (y, h - x)),
    };
    Some(vec![solid(turned)])
}

/// A box with a line of three parts from it to what it is about.
fn line_callouts(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let kind = name.strip_suffix('3')?;
    let usual = [
        18_750.0, -8_333.0, 18_750.0, -16_667.0, 100_000.0, -16_667.0, 112_963.0, -8_333.0,
    ];
    let (bordered, accent) = match kind {
        "callout" => (false, false),
        "borderCallout" => (true, false),
        "accentCallout" => (false, true),
        "accentBorderCallout" => (true, true),
        _ => return None,
    };
    // The line's points come in pairs: how far down, then how far across.
    let mut pen = Pen::default();
    for (at, pair) in usual.as_chunks::<2>().0.iter().enumerate() {
        let down = h * adj(&format!("adj{}", at * 2 + 1), pair[0]);
        let across = w * adj(&format!("adj{}", at * 2 + 2), pair[1]);
        pen.to(across, down);
    }
    let rect = closed(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]);
    let mut outlines = vec![if bordered { solid(rect) } else { body(rect) }];
    if accent {
        let across = w * adj("adj2", usual[1]);
        outlines.push(edge(vec![
            Segment::Move(across, 0.0),
            Segment::Line(across, h),
        ]));
    }
    outlines.push(edge(pen.done()));
    Some(outlines)
}

/// Banners whose top and bottom edges wave.
fn waves(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let (periods, rise, lean, up) = match name {
        "wave" => (
            1_u32,
            adj("adj1", 12_500.0).clamp(0.0, 0.2),
            adj("adj2", 0.0),
            1.0,
        ),
        "doubleWave" => (
            2,
            adj("adj1", 6_250.0).clamp(0.0, 0.125),
            adj("adj2", 0.0),
            1.0,
        ),
        // A tape's edge dips before it rises.
        "flowChartPunchedTape" => (1, 0.1, 0.0, -1.0),
        _ => return None,
    };
    let rise = h * rise;
    let swing = up * rise * 10.0 / 3.0;
    // Leaning, one edge starts further along than the other.
    let lean = 2.0 * w * lean.clamp(-0.1, 0.1);
    let (top, bottom) = if lean > 0.0 {
        ((0.0, w - lean), (lean, w))
    } else {
        ((-lean, w), (0.0, w + lean))
    };
    let mut pen = Pen::start(top.0, rise);
    let step = (top.1 - top.0) / f64::from(periods);
    for period in 0..periods {
        let from = top.0 + step * f64::from(period);
        pen.cubic([
            from + step / 3.0,
            rise - swing,
            from + step * 2.0 / 3.0,
            rise + swing,
            from + step,
            rise,
        ]);
    }
    let low = h - rise;
    let step = (bottom.1 - bottom.0) / f64::from(periods);
    pen.to(bottom.1, low);
    for period in (0..periods).rev() {
        let from = bottom.0 + step * f64::from(period);
        pen.cubic([
            from + step * 2.0 / 3.0,
            low + swing,
            from + step / 3.0,
            low - swing,
            from,
            low,
        ]);
    }
    pen.close();
    Some(vec![solid(pen.done())])
}

/// A sheet rolled up at two ends.
fn scrolls(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let upright = match name {
        "horizontalScroll" => false,
        "verticalScroll" => true,
        _ => return None,
    };
    // Drawn with its rolls at the left and right.
    let (long, tall) = if upright { (h, w) } else { (w, h) };
    let roll = w.min(h) * adj("adj", 12_500.0).clamp(0.0, 0.25);
    let half = roll / 2.0;
    let quarter = FRAC_PI_2;
    let mut pen = Pen::start(0.0, roll);
    pen.arc(half, half, PI, quarter);
    pen.to(long - roll, half).arc(half, half, PI, PI);
    pen.to(long, tall - roll).arc(half, half, 0.0, quarter);
    pen.to(roll, tall - half).arc(half, half, 0.0, PI);
    pen.close();
    let sheet = pen.done();
    // Where each roll lies over the sheet.
    pen.move_to(half, half);
    pen.arc(half, half, 3.0 * quarter, quarter);
    pen.to(roll, tall - half);
    pen.move_to(long - roll, half);
    pen.to(long - roll, tall - roll);
    pen.arc(half, half, PI, -quarter);
    let rolls = pen.done();
    let turn = |segments: Vec<Segment>| {
        if upright {
            moved(&segments, |x, y| (y, x))
        } else {
            segments
        }
    };
    Some(vec![solid(turn(sheet)), edge(turn(rolls))])
}

/// Bursts with uneven points.
fn bursts(name: &str, w: f64, h: f64) -> Option<Vec<Outline>> {
    let points: &[(f64, f64)] = match name {
        "irregularSeal1" => &[
            (10_800.0, 5_800.0),
            (14_522.0, 0.0),
            (14_155.0, 5_325.0),
            (18_380.0, 4_457.0),
            (16_702.0, 7_315.0),
            (21_097.0, 8_137.0),
            (17_607.0, 10_475.0),
            (21_600.0, 13_290.0),
            (16_837.0, 12_942.0),
            (18_145.0, 18_095.0),
            (14_020.0, 14_457.0),
            (13_247.0, 19_737.0),
            (10_532.0, 14_935.0),
            (8_485.0, 21_600.0),
            (7_715.0, 15_627.0),
            (4_762.0, 17_617.0),
            (5_667.0, 13_937.0),
            (135.0, 14_587.0),
            (3_722.0, 11_775.0),
            (0.0, 8_615.0),
            (4_627.0, 7_617.0),
            (370.0, 2_295.0),
            (7_312.0, 6_320.0),
            (8_352.0, 2_295.0),
        ],
        "irregularSeal2" => &[
            (11_462.0, 4_342.0),
            (14_790.0, 0.0),
            (14_525.0, 5_777.0),
            (18_007.0, 3_172.0),
            (16_380.0, 6_532.0),
            (21_600.0, 6_645.0),
            (16_985.0, 9_402.0),
            (18_270.0, 11_290.0),
            (16_380.0, 12_310.0),
            (18_877.0, 15_632.0),
            (14_640.0, 14_350.0),
            (14_942.0, 17_370.0),
            (12_180.0, 15_935.0),
            (11_612.0, 18_842.0),
            (9_872.0, 17_370.0),
            (8_700.0, 19_712.0),
            (7_527.0, 18_125.0),
            (4_917.0, 21_600.0),
            (4_805.0, 18_240.0),
            (1_285.0, 17_825.0),
            (3_330.0, 15_370.0),
            (0.0, 12_877.0),
            (3_935.0, 11_592.0),
            (1_172.0, 8_270.0),
            (5_372.0, 7_817.0),
            (4_502.0, 3_625.0),
            (8_550.0, 6_382.0),
            (9_722.0, 1_887.0),
        ],
        _ => return None,
    };
    Some(vec![solid(grid(points, 21_600.0, 21_600.0, w, h))])
}

/// A cloud in the box: puffs of uneven size round an ellipse.
fn cloud(w: f64, h: f64) -> Vec<Segment> {
    /// Where each puff starts, as a part of the way round.
    const PUFFS: [f64; 10] = [0.0, 0.09, 0.2, 0.31, 0.42, 0.5, 0.6, 0.7, 0.81, 0.91];
    let centre = (w / 2.0, h / 2.0);
    let at = |turn: f64| {
        let (sin, cos) = (turn * TAU).sin_cos();
        (centre.0 + w * 0.41 * cos, centre.1 + h * 0.39 * sin)
    };
    let first = at(0.0);
    let mut pen = Pen::start(first.0, first.1);
    for (puff, from) in PUFFS.iter().enumerate() {
        let (from, to) = (at(*from), at(PUFFS.get(puff + 1).copied().unwrap_or(1.0)));
        let along = (to.0 - from.0, to.1 - from.1);
        // Out from the cloud, as far as the puff is wide.
        let out = (along.1 * 0.6, -along.0 * 0.6);
        pen.cubic([
            from.0 + out.0 + along.0 * 0.05,
            from.1 + out.1 + along.1 * 0.05,
            to.0 + out.0 - along.0 * 0.05,
            to.1 + out.1 - along.1 * 0.05,
            to.0,
            to.1,
        ]);
    }
    pen.close();
    pen.done()
}

/// Shapes that are small pictures.
fn pictures(name: &str, w: f64, h: f64, adj: Adjust<'_>) -> Option<Vec<Outline>> {
    let short = w.min(h);
    let centre = (w / 2.0, h / 2.0);
    Some(match name {
        "cloud" => vec![solid(cloud(w, h))],
        "cloudCallout" => {
            let mut segments = cloud(w, h);
            // Smaller and smaller bubbles lead to who is thinking.
            let tip = (w * adj("adj1", -20_833.0), h * adj("adj2", 62_500.0));
            let edge = 1.0
                / (tip.0 / (w / 2.0).max(f64::EPSILON))
                    .hypot(tip.1 / (h / 2.0).max(f64::EPSILON))
                    .max(f64::EPSILON);
            if edge < 1.0 {
                for (part, size) in [(0.25, 0.07), (0.6, 0.045), (0.92, 0.025)] {
                    let along = edge + (1.0 - edge) * part;
                    let r = short * size;
                    segments.extend(ellipse(
                        centre.0 + tip.0 * along - r,
                        centre.1 + tip.1 * along - r,
                        2.0 * r,
                        2.0 * r,
                        true,
                    ));
                }
            }
            vec![solid(segments)]
        }
        "sun" => {
            let inset = adj("adj", 25_000.0).clamp(0.125, 0.468_75);
            let mut segments = ellipse(
                w * inset,
                h * inset,
                w * (1.0 - 2.0 * inset),
                h * (1.0 - 2.0 * inset),
                true,
            );
            let foot = (0.545 - inset).min(0.48);
            for ray in 0..8 {
                let towards = f64::from(ray) * PI / 4.0;
                let point = |angle: f64, out: f64| {
                    let (sin, cos) = angle.sin_cos();
                    (centre.0 + w * out * cos, centre.1 + h * out * sin)
                };
                segments.extend(closed(&[
                    point(towards - 0.2, foot),
                    point(towards, 0.5),
                    point(towards + 0.2, foot),
                ]));
            }
            vec![solid(segments)]
        }
        "smileyFace" => {
            let mut face = ellipse(0.0, 0.0, w, h, true);
            // The eyes are holes through the face.
            let eye = (w * 0.052, h * 0.052);
            for across in [0.338, 0.662] {
                face.extend(ellipse(
                    w * across - eye.0,
                    h * 0.348 - eye.1,
                    2.0 * eye.0,
                    2.0 * eye.1,
                    false,
                ));
            }
            let curve = adj("adj", 4_653.0).clamp(-0.046_53, 0.046_53);
            let ends = h * (0.7646 - curve);
            let mut pen = Pen::start(w * 0.2296, ends);
            quad(
                &mut pen,
                (centre.0, h * (0.7646 + 3.0 * curve)),
                (w * 0.7704, ends),
            );
            vec![solid(face), edge(pen.done())]
        }
        "noSmoking" => {
            let band = short * adj("adj", 18_750.0).clamp(0.0, 0.5);
            let radii = (w / 2.0 - band, h / 2.0 - band);
            let mut segments = ellipse(0.0, 0.0, w, h, true);
            if radii.0 > 0.0 && radii.1 > 0.0 {
                // What is left of the hole on each side of the bar, which
                // runs from the top left to the bottom right.
                let reach = (band / 2.0 / radii.0.min(radii.1)).min(1.0).acos();
                if reach > 0.0 {
                    let mut pen = Pen::default();
                    for towards in [-PI / 4.0, 3.0 * PI / 4.0] {
                        let (sin, cos) = (towards + reach).sin_cos();
                        pen.move_to(centre.0 + radii.0 * cos, centre.1 + radii.1 * sin);
                        round(&mut pen, centre, radii, towards + reach, towards - reach);
                        pen.close();
                    }
                    segments.extend(pen.done());
                }
            }
            vec![solid(segments)]
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 31] = [
        "corner",
        "diagStripe",
        "halfFrame",
        "nonIsoscelesTrapezoid",
        "flowChartOfflineStorage",
        "lineInv",
        "pieWedge",
        "mathMultiply",
        "bentUpArrow",
        "leftUpArrow",
        "leftRightUpArrow",
        "bentArrow",
        "uturnArrow",
        "rightArrowCallout",
        "leftArrowCallout",
        "upArrowCallout",
        "downArrowCallout",
        "callout3",
        "borderCallout3",
        "accentCallout3",
        "accentBorderCallout3",
        "wave",
        "doubleWave",
        "flowChartPunchedTape",
        "horizontalScroll",
        "verticalScroll",
        "irregularSeal1",
        "irregularSeal2",
        "cloud",
        "cloudCallout",
        "sun",
    ];

    fn numbers(outlines: &[Outline]) -> Vec<f64> {
        outlines
            .iter()
            .flat_map(|outline| &outline.segments)
            .flat_map(|segment| match *segment {
                Segment::Move(x, y) | Segment::Line(x, y) => vec![x, y],
                Segment::Cubic(points) => points.to_vec(),
                Segment::Close => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn every_shape_is_drawn_at_any_size() {
        let usual = |_: &str, usual: f64| usual / 100_000.0;
        for name in NAMES.iter().chain(&["smileyFace", "noSmoking"]) {
            for (w, h) in [(200.0, 100.0), (60.0, 240.0), (120.0, 0.0), (0.0, 0.0)] {
                let outlines = preset(name, w, h, &usual).unwrap_or_else(|| panic!("{name}"));
                assert!(!outlines.is_empty(), "{name}");
                assert!(
                    numbers(&outlines).iter().all(|number| number.is_finite()),
                    "{name} at {w} by {h}"
                );
            }
        }
        assert!(preset("wedgeRectCallout", 10.0, 10.0, &usual).is_none());
        assert!(preset("nothing3", 10.0, 10.0, &usual).is_none());
        assert!(preset("callout1", 10.0, 10.0, &usual).is_none());
    }

    #[test]
    fn an_arrow_callout_points_the_way_its_name_says() {
        let usual = |_: &str, usual: f64| usual / 100_000.0;
        let furthest = |name: &str, pick: fn(&[f64; 2]) -> f64| {
            let numbers = numbers(&preset(name, 200.0, 100.0, &usual).unwrap());
            numbers
                .as_chunks::<2>()
                .0
                .iter()
                .map(pick)
                .fold(f64::MIN, f64::max)
        };
        // The box of a callout pointing right stops short of the right
        // edge; only the arrow's tip, half-way down, reaches it.
        let right = numbers(&preset("rightArrowCallout", 200.0, 100.0, &usual).unwrap());
        let tips: Vec<&[f64; 2]> = right
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|point| (point[0] - 200.0).abs() < 1e-9)
            .collect();
        assert_eq!(tips, [&[200.0, 50.0]]);
        assert!((furthest("downArrowCallout", |point| point[1]) - 100.0).abs() < 1e-9);
        assert!((furthest("upArrowCallout", |point| -point[1])).abs() < 1e-9);
        assert!((furthest("leftArrowCallout", |point| -point[0])).abs() < 1e-9);
    }
}
