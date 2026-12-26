//! Draws the rarer graphs: webs, bubbles and prices.

use std::f64::consts::{FRAC_PI_2, TAU};

use opal_pptx::ChartGroup;
use parley::Layout;
use vello::kurbo::{Affine, BezPath, Circle, Line, Point, Rect, Stroke};
use vello::peniko::{Color, Fill};

use super::{PAD, Plot, Scale, WORDS, kurbo_unit};
use crate::{Painter, colour};

/// How much of the shorter side of a plot the largest bubble's radius is.
const LARGEST_BUBBLE: f64 = 0.125;
/// How much of a category's width a price's box takes up, each side of
/// its line.
const PRICE_BOX: f64 = 0.2;

impl Painter<'_> {
    /// Draws a web: a spoke out from the middle for each category, a ring
    /// round them at each mark of the scale, and each series as a line
    /// round the spokes, `filled` or not.
    pub(super) fn radar(
        &mut self,
        group: &ChartGroup,
        filled: bool,
        area: Rect,
        onto: Affine,
        (ink, font): (Color, Option<&str>),
    ) {
        let slots = group
            .series
            .iter()
            .map(|series| series.values.len().max(series.categories.len()))
            .max()
            .unwrap_or(0);
        let (low, high) = group
            .series
            .iter()
            .flat_map(|series| series.values.iter().flatten().copied())
            .fold((f64::MAX, f64::MIN), |(low, high), value| {
                (low.min(value), high.max(value))
            });
        if slots == 0 || low > high {
            return;
        }
        let scale = Scale::round(low, high, true);
        let names: Vec<Layout<u32>> = (0..slots)
            .map(|slot| {
                let name = group
                    .series
                    .iter()
                    .find_map(|series| series.categories.get(slot).filter(|name| !name.is_empty()))
                    .cloned()
                    .unwrap_or_else(|| (slot + 1).to_string());
                self.words(&name, WORDS, false, font)
            })
            .collect();
        let (wide, tall) = names.iter().fold((0.0, WORDS), |(wide, tall), name| {
            (
                f64::max(wide, f64::from(name.width())),
                f64::max(tall, f64::from(name.height())),
            )
        });
        // Room for the names round the outside.
        let radius = (area.width() / 2.0 - wide - PAD).min(area.height() / 2.0 - tall - PAD);
        if radius < 8.0 {
            return;
        }
        let centre = area.center();
        // From the top, the way a clock's hands go.
        #[allow(clippy::cast_precision_loss)]
        let spoke = |slot: usize| kurbo_unit(-FRAC_PI_2 + TAU * slot as f64 / slots as f64);
        let at = |slot: usize, value: f64| centre + radius * scale.along(value) * spoke(slot);
        let faint = ink.multiply_alpha(0.15);
        let thin = Stroke::new(0.75);
        for mark in scale.marks().into_iter().skip(1) {
            let mut ring = BezPath::new();
            ring.move_to(at(0, mark));
            for slot in 1..slots {
                ring.line_to(at(slot, mark));
            }
            ring.close_path();
            self.scene.stroke(&thin, onto, faint, None, &ring);
            let layout = self.words(&scale.name(mark), WORDS * 0.8, false, font);
            let beside = at(0, mark) - (PAD / 2.0, 0.0);
            self.write(&layout, beside, (1.0, 0.5), onto, ink.multiply_alpha(0.7));
        }
        for slot in 0..slots {
            let line = Line::new(centre, at(slot, scale.high));
            self.scene.stroke(&thin, onto, faint, None, &line);
        }
        for series in &group.series {
            let shade = colour(series.colour);
            let points: Vec<Point> = series
                .values
                .iter()
                .enumerate()
                .filter_map(|(slot, value)| Some(at(slot, (*value)?)))
                .collect();
            let Some((first, rest)) = points.split_first() else {
                continue;
            };
            let mut round = BezPath::new();
            round.move_to(*first);
            for point in rest {
                round.line_to(*point);
            }
            round.close_path();
            if filled {
                let wash = shade.multiply_alpha(0.35);
                self.scene.fill(Fill::NonZero, onto, wash, None, &round);
            }
            self.scene
                .stroke(&Stroke::new(1.5), onto, shade, None, &round);
            if series.markers {
                for point in points {
                    let dot = Circle::new(point, 3.0);
                    self.scene.fill(Fill::NonZero, onto, shade, None, &dot);
                }
            }
        }
        for (slot, name) in names.iter().enumerate() {
            // Each name is beyond the end of its spoke, on the side of it
            // away from the middle.
            let out = spoke(slot);
            let end = centre + (radius + PAD) * out;
            let anchor = (0.5 - out.x / 2.0, 0.5 - out.y / 2.0);
            self.write(name, end, anchor, onto, ink);
        }
    }

    /// Draws a group's bubbles: each a circle at its own x on the scale
    /// `xs`, as large in area as its size beside the largest.
    pub(super) fn bubbles(&mut self, group: &ChartGroup, xs: Scale, plot: &Plot, onto: Affine) {
        let largest = group
            .series
            .iter()
            .flat_map(|series| series.sizes.iter().flatten().copied())
            .fold(0.0, f64::max);
        let most = plot.within.width().min(plot.within.height()) * LARGEST_BUBBLE;
        for series in &group.series {
            let shade = colour(series.colour).multiply_alpha(0.8);
            for (slot, value) in series.values.iter().enumerate() {
                let Some(value) = *value else {
                    continue;
                };
                // With no x of its own, a bubble is at its place; with no
                // size, it is as large as any.
                #[allow(clippy::cast_precision_loss)]
                let x = series
                    .xs
                    .get(slot)
                    .copied()
                    .flatten()
                    .unwrap_or(slot as f64 + 1.0);
                let size = series.sizes.get(slot).copied().flatten().unwrap_or(largest);
                let part = if largest > 0.0 { size / largest } else { 1.0 };
                if part <= 0.0 {
                    continue;
                }
                let bubble = Circle::new(plot.point(xs.along(x), value), most * part.sqrt());
                self.scene.fill(Fill::NonZero, onto, shade, None, &bubble);
                self.scene
                    .stroke(&Stroke::new(0.75), onto, Color::WHITE, None, &bubble);
            }
        }
    }

    /// Draws a group's prices: for each category a line from its low to
    /// its high. With an open as well, a box between open and close,
    /// hollow where the price rose and solid where it fell; without, a
    /// mark at the close.
    pub(super) fn stock(&mut self, group: &ChartGroup, plot: &Plot, onto: Affine, ink: Color) {
        // The series come as open, high, low and close, or without the
        // open.
        let (open, high, low, close) = match group.series.len() {
            0..=2 => return,
            3 => (None, 0, 1, 2),
            _ => (Some(0), 1, 2, 3),
        };
        let value =
            |series: usize, slot: usize| group.series[series].values.get(slot).copied().flatten();
        let slots = group.series[high].values.len();
        let half = plot.within.width() / plot.slots.max(1.0) * PRICE_BOX;
        let line = Stroke::new(1.0);
        for slot in 0..slots {
            #[allow(clippy::cast_precision_loss)]
            let place = slot as f64 + 0.5;
            if let (Some(top), Some(bottom)) = (value(high, slot), value(low, slot)) {
                let range = Line::new(plot.point(place, top), plot.point(place, bottom));
                self.scene.stroke(&line, onto, ink, None, &range);
            }
            let Some(end) = value(close, slot) else {
                continue;
            };
            let end_at = plot.point(place, end);
            if let Some(start) = open.and_then(|open| value(open, slot)) {
                let start_at = plot.point(place, start);
                let body = Rect::new(
                    end_at.x - half,
                    start_at.y.min(end_at.y),
                    end_at.x + half,
                    start_at.y.max(end_at.y),
                );
                let inside = if end >= start { Color::WHITE } else { ink };
                self.scene.fill(Fill::NonZero, onto, inside, None, &body);
                self.scene.stroke(&line, onto, ink, None, &body);
            } else {
                let mark = Line::new(end_at, end_at + (half, 0.0));
                self.scene.stroke(&Stroke::new(1.5), onto, ink, None, &mark);
            }
        }
    }
}
