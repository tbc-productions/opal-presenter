//! Shapes' outlines: the preset shapes by name, with their adjustments,
//! and custom paths, each worked out for a shape's own width and height
//! with the top left corner at the origin.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use roxmltree::Node;

use crate::drawing::number;

mod last;
mod more;
mod rare;

/// One step of an outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    /// Starts a new figure here.
    Move(f64, f64),
    /// A straight line to here.
    Line(f64, f64),
    /// A cubic curve by two control points to an end point.
    Cubic([f64; 6]),
    /// Closes the figure back to its start.
    Close,
}

/// One outline of a shape. A shape can have several, such as a ring's
/// outer and inner edges in one, or a part that is only stroked.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    /// Its steps.
    pub segments: Vec<Segment>,
    /// Whether the shape's fill fills it.
    pub filled: bool,
    /// Whether the shape's line is drawn along it.
    pub stroked: bool,
}

/// How far a cubic's control points sit along a quarter circle's tangents,
/// as a fraction of the radius.
const KAPPA: f64 = 0.552_284_749_830_793_4;

/// Builds an outline step by step.
#[derive(Default)]
struct Pen {
    segments: Vec<Segment>,
    at: (f64, f64),
}

impl Pen {
    fn start(x: f64, y: f64) -> Self {
        let mut pen = Self::default();
        pen.to(x, y);
        pen
    }

    /// Moves to the first point, and draws a line to every one after.
    fn to(&mut self, x: f64, y: f64) -> &mut Self {
        self.segments.push(if self.segments.is_empty() {
            Segment::Move(x, y)
        } else {
            Segment::Line(x, y)
        });
        self.at = (x, y);
        self
    }

    fn move_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.segments.push(Segment::Move(x, y));
        self.at = (x, y);
        self
    }

    fn cubic(&mut self, points: [f64; 6]) -> &mut Self {
        self.segments.push(Segment::Cubic(points));
        self.at = (points[4], points[5]);
        self
    }

    fn close(&mut self) -> &mut Self {
        self.segments.push(Segment::Close);
        self
    }

    /// A quarter turn round a corner: from here to `(x, y)`, leaving along
    /// the x axis when `across_first`, else along the y axis.
    fn corner(&mut self, x: f64, y: f64, across_first: bool) -> &mut Self {
        let (fx, fy) = self.at;
        let (dx, dy) = ((x - fx) * KAPPA, (y - fy) * KAPPA);
        let points = if across_first {
            [fx + dx, fy, x, y - dy, x, y]
        } else {
            [fx, fy + dy, x - dx, y, x, y]
        };
        self.cubic(points)
    }

    /// An arc of the ellipse with radii `rx` and `ry` from here, starting
    /// at the angle `start` and sweeping `sweep`, both in radians measured
    /// clockwise from the x axis as the eye sees them.
    fn arc(&mut self, rx: f64, ry: f64, start: f64, sweep: f64) -> &mut Self {
        if rx <= 0.0 || ry <= 0.0 || sweep == 0.0 {
            return self;
        }
        // The angle as the eye sees it, to the ellipse's own parameter.
        let parameter = |angle: f64| (rx * angle.sin()).atan2(ry * angle.cos());
        let from = parameter(start);
        let mut to = parameter(start + sweep);
        // The same way round as the sweep, and as near its length as the
        // whole turns allow.
        while sweep > 0.0 && to <= from {
            to += TAU;
        }
        while sweep < 0.0 && to >= from {
            to -= TAU;
        }
        if sweep.abs() >= TAU {
            to = from + TAU.copysign(sweep);
        } else {
            while (to - from).abs() + PI < sweep.abs() {
                to += TAU.copysign(sweep);
            }
        }
        let centre = (self.at.0 - rx * from.cos(), self.at.1 - ry * from.sin());
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let pieces = ((to - from).abs() / FRAC_PI_2).ceil().max(1.0) as usize;
        #[allow(clippy::cast_precision_loss)]
        let step = (to - from) / pieces as f64;
        let handle = 4.0 / 3.0 * (step / 4.0).tan();
        let mut angle = from;
        for _ in 0..pieces {
            let next = angle + step;
            let (sin0, cos0) = angle.sin_cos();
            let (sin1, cos1) = next.sin_cos();
            self.cubic([
                centre.0 + rx * (cos0 - handle * sin0),
                centre.1 + ry * (sin0 + handle * cos0),
                centre.0 + rx * (cos1 + handle * sin1),
                centre.1 + ry * (sin1 - handle * cos1),
                centre.0 + rx * cos1,
                centre.1 + ry * sin1,
            ]);
            angle = next;
        }
        self
    }

    fn done(&mut self) -> Vec<Segment> {
        std::mem::take(&mut self.segments)
    }
}

fn closed(points: &[(f64, f64)]) -> Vec<Segment> {
    let mut pen = Pen::default();
    for (x, y) in points {
        pen.to(*x, *y);
    }
    pen.close().done()
}

fn ellipse(x: f64, y: f64, width: f64, height: f64, clockwise: bool) -> Vec<Segment> {
    let mut pen = Pen::start(x, y + height / 2.0);
    pen.arc(
        width / 2.0,
        height / 2.0,
        PI,
        if clockwise { TAU } else { -TAU },
    );
    pen.close().done()
}

/// A rectangle with each corner rounded by its own radius, from the top
/// left clockwise.
fn rounded(width: f64, height: f64, radii: [f64; 4]) -> Vec<Segment> {
    let [tl, tr, br, bl] = radii;
    let mut pen = Pen::start(tl, 0.0);
    pen.to(width - tr, 0.0);
    if tr > 0.0 {
        pen.corner(width, tr, true);
    }
    pen.to(width, height - br);
    if br > 0.0 {
        pen.corner(width - br, height, false);
    }
    pen.to(bl, height);
    if bl > 0.0 {
        pen.corner(0.0, height - bl, true);
    }
    pen.to(0.0, tl);
    if tl > 0.0 {
        pen.corner(tl, 0.0, false);
    }
    pen.close().done()
}

/// The outlines of the preset shape called `name`, `width` by `height`.
/// `None` for a preset this doesn't draw.
#[allow(clippy::too_many_lines, clippy::many_single_char_names)]
pub(crate) fn preset(
    name: &str,
    width: f64,
    height: f64,
    adjust: &[(String, f64)],
) -> Option<Vec<Outline>> {
    // A box is never less than nothing.
    let sound = |length: f64| {
        if length.is_finite() {
            length.max(0.0)
        } else {
            0.0
        }
    };
    let (w, h) = (sound(width), sound(height));
    let short = w.min(h);
    // An adjustment by name, as a fraction (they are in thousandths of a
    // percent), or the preset's own value for it.
    let adj = |name: &str, usual: f64| {
        adjust
            .iter()
            .find(|(found, _)| found == name)
            .map_or(usual, |(_, value)| *value)
            / 100_000.0
    };
    let solid = |segments| {
        Some(vec![Outline {
            segments,
            filled: true,
            stroked: true,
        }])
    };
    match name {
        "rect" | "flowChartProcess" => solid(closed(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)])),
        "line" | "straightConnector1" => Some(vec![Outline {
            segments: vec![Segment::Move(0.0, 0.0), Segment::Line(w, h)],
            filled: false,
            stroked: true,
        }]),
        "ellipse" | "flowChartConnector" => solid(ellipse(0.0, 0.0, w, h, true)),
        "roundRect" | "flowChartAlternateProcess" => {
            let radius = short * adj("adj", 16_667.0).clamp(0.0, 0.5);
            solid(rounded(w, h, [radius; 4]))
        }
        "round1Rect" => {
            let radius = short * adj("adj", 16_667.0).clamp(0.0, 0.5);
            solid(rounded(w, h, [0.0, radius, 0.0, 0.0]))
        }
        "round2SameRect" => {
            let top = short * adj("adj1", 16_667.0).clamp(0.0, 0.5);
            let bottom = short * adj("adj2", 0.0).clamp(0.0, 0.5);
            solid(rounded(w, h, [top, top, bottom, bottom]))
        }
        "round2DiagRect" => {
            let first = short * adj("adj1", 16_667.0).clamp(0.0, 0.5);
            let second = short * adj("adj2", 0.0).clamp(0.0, 0.5);
            solid(rounded(w, h, [first, second, first, second]))
        }
        "triangle" => {
            let apex = w * adj("adj", 50_000.0).clamp(0.0, 1.0);
            solid(closed(&[(apex, 0.0), (w, h), (0.0, h)]))
        }
        "rtTriangle" => solid(closed(&[(0.0, 0.0), (w, h), (0.0, h)])),
        "diamond" | "flowChartDecision" => solid(closed(&[
            (w / 2.0, 0.0),
            (w, h / 2.0),
            (w / 2.0, h),
            (0.0, h / 2.0),
        ])),
        "parallelogram" => {
            let lean = (short * adj("adj", 25_000.0)).clamp(0.0, w);
            solid(closed(&[(lean, 0.0), (w, 0.0), (w - lean, h), (0.0, h)]))
        }
        "trapezoid" => {
            let lean = (short * adj("adj", 25_000.0)).clamp(0.0, w / 2.0);
            solid(closed(&[(lean, 0.0), (w - lean, 0.0), (w, h), (0.0, h)]))
        }
        "hexagon" => {
            let lean = (short * adj("adj", 25_000.0)).clamp(0.0, w / 2.0);
            solid(closed(&[
                (lean, 0.0),
                (w - lean, 0.0),
                (w, h / 2.0),
                (w - lean, h),
                (lean, h),
                (0.0, h / 2.0),
            ]))
        }
        "octagon" => {
            let cut = short * adj("adj", 29_289.0).clamp(0.0, 0.5);
            solid(closed(&[
                (cut, 0.0),
                (w - cut, 0.0),
                (w, cut),
                (w, h - cut),
                (w - cut, h),
                (cut, h),
                (0.0, h - cut),
                (0.0, cut),
            ]))
        }
        "pentagon" => solid(star(w, h, 5, 1.0)),
        "star5" => solid(star(w, h, 10, 0.381_966)),
        "star4" => solid(star(w, h, 8, adj("adj", 12_500.0) * 2.0)),
        "star6" => solid(star(w, h, 12, 0.577_35)),
        "star8" => solid(star(w, h, 16, adj("adj", 37_500.0) * 2.0)),
        "rightArrow" | "leftArrow" | "upArrow" | "downArrow" => {
            // Drawn pointing right in a box as long as the arrow, then
            // turned to point its own way.
            let upright = matches!(name, "upArrow" | "downArrow");
            let (long, wide) = if upright { (h, w) } else { (w, h) };
            let shaft = wide * adj("adj1", 50_000.0).clamp(0.0, 1.0) / 2.0;
            let head = (short * adj("adj2", 50_000.0)).clamp(0.0, long);
            let middle = wide / 2.0;
            let right = [
                (0.0, middle - shaft),
                (long - head, middle - shaft),
                (long - head, 0.0),
                (long, middle),
                (long - head, wide),
                (long - head, middle + shaft),
                (0.0, middle + shaft),
            ];
            let points: Vec<(f64, f64)> = right
                .iter()
                .map(|&(along, across)| match name {
                    "rightArrow" => (along, across),
                    "leftArrow" => (w - along, across),
                    "downArrow" => (across, along),
                    _ => (across, h - along),
                })
                .collect();
            solid(closed(&points))
        }
        "chevron" | "homePlate" => {
            let point = (short * adj("adj", 50_000.0)).clamp(0.0, w);
            let mut points = vec![(0.0, 0.0), (w - point, 0.0), (w, h / 2.0), (w - point, h)];
            points.push((0.0, h));
            if name == "chevron" {
                points.push((point, h / 2.0));
            }
            solid(closed(&points))
        }
        "plus" => {
            let arm = short * adj("adj", 25_000.0).clamp(0.0, 0.5);
            solid(closed(&[
                (arm, 0.0),
                (w - arm, 0.0),
                (w - arm, arm),
                (w, arm),
                (w, h - arm),
                (w - arm, h - arm),
                (w - arm, h),
                (arm, h),
                (arm, h - arm),
                (0.0, h - arm),
                (0.0, arm),
                (arm, arm),
            ]))
        }
        "frame" => {
            let edge = short * adj("adj1", 12_500.0).clamp(0.0, 0.5);
            let mut segments = closed(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]);
            // The hole goes the other way round, so it is left unfilled.
            segments.extend(closed(&[
                (edge, edge),
                (edge, h - edge),
                (w - edge, h - edge),
                (w - edge, edge),
            ]));
            solid(segments)
        }
        "donut" => {
            let edge = short * adj("adj", 25_000.0).clamp(0.0, 0.5);
            let mut segments = ellipse(0.0, 0.0, w, h, true);
            segments.extend(ellipse(edge, edge, w - 2.0 * edge, h - 2.0 * edge, false));
            solid(segments)
        }
        _ => more::preset(name, w, h, &adj),
    }
}

/// A star or regular polygon in the box: `points` corners in turn, from
/// the top, every second one pulled in to `inner` of the way out.
fn star(width: f64, height: f64, points: u32, inner: f64) -> Vec<Segment> {
    let corners: Vec<(f64, f64)> = (0..points)
        .map(|at| {
            let angle = TAU * f64::from(at) / f64::from(points) - FRAC_PI_2;
            let reach = if at % 2 == 1 {
                inner.clamp(0.0, 1.0)
            } else {
                1.0
            };
            (
                width / 2.0 * (1.0 + reach * angle.cos()),
                height / 2.0 * (1.0 + reach * angle.sin()),
            )
        })
        .collect();
    closed(&corners)
}

/// The outlines of a custom shape (`custGeom`), `width` by `height`.
/// `None` when a path uses something this doesn't work out, such as a
/// point given by a formula.
pub(crate) fn custom(geometry: Node<'_, '_>, width: f64, height: f64) -> Option<Vec<Outline>> {
    let paths = geometry
        .children()
        .find(|node| node.has_tag_name("pathLst"))?;
    let mut outlines = Vec::new();
    for path in paths.children().filter(|node| node.has_tag_name("path")) {
        // A path can have its own scale, stretched to the shape's box.
        let scale = |name: &str, whole: f64| {
            number(path, name)
                .filter(|size| *size > 0.0)
                .map_or(1.0, |size| whole / size)
        };
        let (sx, sy) = (scale("w", width), scale("h", height));
        let point = |node: Node<'_, '_>| Some((number(node, "x")? * sx, number(node, "y")? * sy));
        let points = |node: Node<'_, '_>| {
            node.children()
                .filter(|point| point.has_tag_name("pt"))
                .map(point)
                .collect::<Option<Vec<_>>>()
        };
        let mut pen = Pen::default();
        for step in path.children().filter(Node::is_element) {
            match (step.tag_name().name(), points(step)?.as_slice()) {
                ("moveTo", [to]) => {
                    pen.move_to(to.0, to.1);
                }
                ("lnTo", [to]) => {
                    pen.to(to.0, to.1);
                }
                ("cubicBezTo", [a, b, to]) => {
                    pen.cubic([a.0, a.1, b.0, b.1, to.0, to.1]);
                }
                ("quadBezTo", [control, to]) => {
                    let from = pen.at;
                    let third = |from: f64, control: f64| from + (control - from) * 2.0 / 3.0;
                    pen.cubic([
                        third(from.0, control.0),
                        third(from.1, control.1),
                        third(to.0, control.0),
                        third(to.1, control.1),
                        to.0,
                        to.1,
                    ]);
                }
                ("arcTo", _) => {
                    // Angles are in sixty-thousandths of a degree.
                    let angle = |name: &str| Some(number(step, name)?.to_radians() / 60_000.0);
                    pen.arc(
                        number(step, "wR")? * sx,
                        number(step, "hR")? * sy,
                        angle("stAng")?,
                        angle("swAng")?,
                    );
                }
                ("close", _) => {
                    pen.close();
                }
                _ => return None,
            }
        }
        outlines.push(Outline {
            segments: pen.done(),
            filled: path.attribute("fill") != Some("none"),
            stroked: !matches!(path.attribute("stroke"), Some("0" | "false")),
        });
    }
    Some(outlines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ends(outline: &Outline) -> Vec<(f64, f64)> {
        outline
            .segments
            .iter()
            .filter_map(|segment| match segment {
                Segment::Move(x, y) | Segment::Line(x, y) => Some((x.round(), y.round())),
                Segment::Cubic(points) => Some((points[4].round(), points[5].round())),
                Segment::Close => None,
            })
            .collect()
    }

    #[test]
    fn presets_follow_their_adjustments() {
        let rounded = preset("roundRect", 200.0, 100.0, &[("adj".into(), 50_000.0)]).unwrap();
        // Half the short side: the ends are half circles.
        assert_eq!(
            ends(&rounded[0]),
            [
                (50.0, 0.0),
                (150.0, 0.0),
                (200.0, 50.0),
                (200.0, 50.0),
                (150.0, 100.0),
                (50.0, 100.0),
                (0.0, 50.0),
                (0.0, 50.0),
                (50.0, 0.0)
            ]
        );
        let arrow = preset("leftArrow", 200.0, 100.0, &[]).unwrap();
        assert!(
            ends(&arrow[0]).contains(&(0.0, 50.0)),
            "the point is on the left"
        );
        let line = preset("line", 30.0, 40.0, &[]).unwrap();
        assert!(!line[0].filled && line[0].stroked);
        assert_eq!(preset("gear60", 10.0, 10.0, &[]), None);
    }

    #[test]
    fn a_custom_path_is_stretched_to_the_shape_and_its_arcs_end_where_they_should() {
        let xml = roxmltree::Document::parse(
            r#"<custGeom><pathLst><path w="100" h="100" fill="none">
            <moveTo><pt x="0" y="50"/></moveTo>
            <arcTo wR="50" hR="50" stAng="10800000" swAng="10800000"/>
            <lnTo><pt x="100" y="100"/></lnTo><close/></path></pathLst></custGeom>"#,
        )
        .unwrap();
        let outlines = custom(xml.root_element(), 200.0, 400.0).unwrap();
        assert!(!outlines[0].filled && outlines[0].stroked);
        // Half a turn over the top, from the left edge to the right edge.
        assert_eq!(
            ends(&outlines[0]),
            [(0.0, 200.0), (100.0, 0.0), (200.0, 200.0), (200.0, 400.0)]
        );
        let formula = roxmltree::Document::parse(
            r#"<custGeom><pathLst><path><moveTo><pt x="x1" y="0"/></moveTo></path></pathLst></custGeom>"#,
        )
        .unwrap();
        assert_eq!(custom(formula.root_element(), 1.0, 1.0), None);
    }
}
