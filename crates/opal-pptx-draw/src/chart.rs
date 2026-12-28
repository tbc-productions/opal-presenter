//! Draws graphs: their heading, key, axes and what they plot.

use std::borrow::Cow;
use std::f64::consts::{FRAC_PI_2, TAU};

use opal_pptx::{Chart, ChartGroup, ChartKind, LegendSide, Series, Stacking};
use parley::{FontFamily, FontWeight, Layout, LineHeight, StyleProperty};
use vello::kurbo::{Affine, Arc, BezPath, Circle, Line, Point, Rect, Stroke};
use vello::peniko::{Color, Fill};

use super::{Ink, Painter, colour, draw_layout};

mod rarer;

/// The space round a graph's parts, in points.
const PAD: f64 = 6.0;
/// The size of a graph's heading, and of its other words and numbers.
const HEADING: f64 = 18.0;
const WORDS: f64 = 12.0;
/// The side of the square of colour beside each name in the key.
const SWATCH: f64 = 8.0;

/// The values an axis runs between, and how far apart its marks are.
#[derive(Clone, Copy)]
struct Scale {
    low: f64,
    high: f64,
    step: f64,
    /// Whether the values are shares of a whole, written as percentages.
    shares: bool,
}

impl Scale {
    /// A scale with round marks that takes in `low` to `high`, and zero
    /// when `from_zero` or when the values are not far from it.
    fn round(low: f64, high: f64, from_zero: bool) -> Self {
        let (mut low, mut high) = if low <= high { (low, high) } else { (0.0, 1.0) };
        if from_zero || (low >= 0.0 && high - low > high / 6.0) {
            low = low.min(0.0);
        }
        if from_zero || (high <= 0.0 && high - low > -low / 6.0) {
            high = high.max(0.0);
        }
        if (high - low).abs() < f64::EPSILON {
            high = low + 1.0;
        }
        let rough = (high - low) / 5.0;
        let size = 10_f64.powf(rough.log10().floor());
        let step = size
            * match rough / size {
                part if part <= 1.0 => 1.0,
                part if part <= 2.0 => 2.0,
                part if part <= 5.0 => 5.0,
                _ => 10.0,
            };
        Self {
            low: (low / step).floor() * step,
            high: (high / step).ceil() * step,
            step,
            shares: false,
        }
    }

    /// The shares of a whole, a fifth apart.
    const SHARES: Self = Self {
        low: 0.0,
        high: 1.0,
        step: 0.2,
        shares: true,
    };

    /// Its marks' values, in order.
    fn marks(self) -> Vec<f64> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let count = (((self.high - self.low) / self.step).round() as usize).min(50);
        #[allow(clippy::cast_precision_loss)]
        (0..=count)
            .map(|mark| self.low + self.step * mark as f64)
            .collect()
    }

    /// How far along the axis `value` is, from 0 to 1.
    fn along(self, value: f64) -> f64 {
        ((value - self.low) / (self.high - self.low)).clamp(0.0, 1.0)
    }

    /// A mark's value in words.
    fn name(self, value: f64) -> String {
        if self.shares {
            return format!("{:.0}%", value * 100.0);
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let places = if self.step >= 1.0 {
            0
        } else {
            (-self.step.log10().floor()).clamp(0.0, 6.0) as usize
        };
        format!("{value:.places$}")
    }
}

/// A value in words, with no more decimal places than it needs.
fn plain(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// Where a graph plots: the rectangle, its value axis, and whether its
/// categories run up the side with the values across.
struct Plot {
    within: Rect,
    scale: Scale,
    across: bool,
    /// How many categories share the other axis.
    slots: f64,
}

impl Plot {
    /// The point for a place along the categories (0 at the start of the
    /// first, 1 at the start of the second) and a value.
    fn point(&self, place: f64, value: f64) -> Point {
        let (place, value) = (place / self.slots.max(1.0), self.scale.along(value));
        let within = self.within;
        if self.across {
            Point::new(
                within.x0 + value * within.width(),
                within.y1 - place * within.height(),
            )
        } else {
            Point::new(
                within.x0 + place * within.width(),
                within.y1 - value * within.height(),
            )
        }
    }

    /// The value bars and areas grow from.
    fn base(&self) -> f64 {
        0.0_f64.clamp(self.scale.low, self.scale.high)
    }
}

/// Each series' value at each category once stacked: where it starts
/// and where it ends.
fn stacked(series: &[Series], slots: usize, stacking: Stacking) -> Vec<Vec<Option<(f64, f64)>>> {
    let value = |one: &Series, slot: usize| one.values.get(slot).copied().flatten();
    let mut rises = vec![0.0; slots];
    let mut falls = vec![0.0; slots];
    let wholes: Vec<f64> = (0..slots)
        .map(|slot| {
            series
                .iter()
                .filter_map(|one| value(one, slot))
                .map(f64::abs)
                .sum()
        })
        .collect();
    series
        .iter()
        .map(|one| {
            (0..slots)
                .map(|slot| {
                    let mut value = value(one, slot)?;
                    match stacking {
                        Stacking::None => return Some((0.0, value)),
                        Stacking::Percent if wholes[slot] > 0.0 => value /= wholes[slot],
                        Stacking::Percent | Stacking::Stacked => {}
                    }
                    let from = if value >= 0.0 {
                        &mut rises[slot]
                    } else {
                        &mut falls[slot]
                    };
                    let start = *from;
                    *from += value;
                    Some((start, *from))
                })
                .collect()
        })
        .collect()
}

/// White on a dark colour, and the graph's own ink on a light one.
fn over(behind: Color, ink: Color) -> Color {
    let [red, green, blue, _] = behind.components;
    if 0.299 * red + 0.587 * green + 0.114 * blue < 0.55 {
        Color::WHITE
    } else {
        ink
    }
}

impl Painter<'_> {
    /// Lays out a few words of a graph.
    #[allow(clippy::cast_possible_truncation)]
    fn words(&mut self, words: &str, size: f64, bold: bool, font: Option<&str>) -> Layout<u32> {
        let (font_cx, layout_cx, fonts) = self.text.parts();
        let mut builder = layout_cx.ranged_builder(font_cx, words, 1.0, false);
        builder.push_default(StyleProperty::Brush(0));
        builder.push_default(StyleProperty::FontSize(size as f32));
        builder.push_default(StyleProperty::LineHeight(LineHeight::MetricsRelative(1.0)));
        if bold {
            builder.push_default(StyleProperty::FontWeight(FontWeight::BOLD));
        }
        builder.push_default(StyleProperty::FontFamily(FontFamily::List(Cow::Owned(
            fonts.families(&self.fonts.list(font.unwrap_or("")), Some(self.fonts.scope)),
        ))));
        let mut layout = builder.build(words);
        layout.break_all_lines(None);
        layout
    }

    /// Draws `layout` with the point `anchor` of the way across and down
    /// it at `at`.
    fn write(
        &mut self,
        layout: &Layout<u32>,
        at: Point,
        anchor: (f64, f64),
        onto: Affine,
        ink: Color,
    ) {
        let (width, height) = (f64::from(layout.width()), f64::from(layout.height()));
        let place = onto * Affine::translate((at.x - width * anchor.0, at.y - height * anchor.1));
        draw_layout(self.scene, layout, place, &[Ink::plain(ink)], None);
    }

    /// Draws a graph in `bounds`, which `onto` places on the output.
    pub(super) fn chart(&mut self, chart: &Chart, bounds: Rect, onto: Affine) {
        let ink = colour(chart.text);
        let font = chart.font.as_deref();
        let mut area = bounds.inset(-PAD);
        if let Some(title) = &chart.title {
            let layout = self.words(title, HEADING, false, font);
            self.write(
                &layout,
                Point::new(area.center().x, area.y0),
                (0.5, 0.0),
                onto,
                ink,
            );
            area.y0 += f64::from(layout.height()) + PAD;
        }
        let Some(first) = chart.groups.first() else {
            return;
        };
        let pie = matches!(first.kind, ChartKind::Pie { .. });
        if let Some(side) = chart.legend {
            let entries: Vec<(String, Color)> = if first.kind == ChartKind::Surface {
                // Each band of values the surface reaches, and its colour.
                let scale = surface_scale(first);
                let marks = scale.marks();
                let bands = marks.windows(2).enumerate().map(|(band, ends)| {
                    let name = format!("{}–{}", scale.name(ends[0]), scale.name(ends[1]));
                    (name, band_colour(first, band))
                });
                bands.collect()
            } else if pie {
                first.series.first().map_or_else(Vec::new, |series| {
                    (0..series.values.len())
                        .map(|slot| {
                            let name = series.categories.get(slot).cloned().unwrap_or_default();
                            (name, colour(series.colour_at(slot)))
                        })
                        .collect()
                })
            } else {
                chart
                    .groups
                    .iter()
                    .flat_map(|group| &group.series)
                    .map(|series| (series.name.clone(), colour(series.colour)))
                    .collect()
            };
            area = self.legend(&entries, side, area, onto, (ink, font));
        }
        if area.width() < 8.0 || area.height() < 8.0 {
            return;
        }
        match first.kind {
            ChartKind::Pie { hole } => match &first.beside {
                Some(beside) => self.pie_beside(first, beside, area, onto, (ink, font)),
                None => self.pie(first, hole, area, onto, (ink, font)),
            },
            ChartKind::Radar { filled } => self.radar(first, filled, area, onto, (ink, font)),
            ChartKind::Surface => self.surface(first, area, onto, (ink, font)),
            _ => self.plotted(chart, area, onto),
        }
    }

    /// Draws a graph's key on one side of `area`, and gives back what is
    /// left of it.
    fn legend(
        &mut self,
        entries: &[(String, Color)],
        side: LegendSide,
        mut area: Rect,
        onto: Affine,
        (ink, font): (Color, Option<&str>),
    ) -> Rect {
        let names: Vec<Layout<u32>> = entries
            .iter()
            .map(|(name, _)| self.words(name, WORDS, false, font))
            .collect();
        let Some(tall) = names.first().map(|name| f64::from(name.height())) else {
            return area;
        };
        let lead = SWATCH + PAD;
        let widths: Vec<f64> = names
            .iter()
            .map(|name| f64::from(name.width()) + lead)
            .collect();
        let swatch = |painter: &mut Self, at: Point, entry: usize| {
            let square = Rect::new(
                at.x,
                at.y - SWATCH / 2.0,
                at.x + SWATCH,
                at.y + SWATCH / 2.0,
            );
            painter
                .scene
                .fill(Fill::NonZero, onto, entries[entry].1, None, &square);
            let beside = Point::new(at.x + lead, at.y);
            painter.write(&names[entry], beside, (0.0, 0.5), onto, ink);
        };
        if matches!(side, LegendSide::Left | LegendSide::Right) {
            let wide = widths
                .iter()
                .copied()
                .fold(0.0, f64::max)
                .min(area.width() / 2.0);
            let row = tall + 4.0;
            #[allow(clippy::cast_precision_loss)]
            let top = area.center().y - row * entries.len() as f64 / 2.0;
            let left = if side == LegendSide::Left {
                area.x0 += wide + PAD * 2.0;
                area.x0 - wide - PAD * 2.0
            } else {
                area.x1 -= wide + PAD * 2.0;
                area.x1 + PAD * 2.0
            };
            for entry in 0..entries.len() {
                #[allow(clippy::cast_precision_loss)]
                let middle = top + row * (entry as f64 + 0.5);
                swatch(self, Point::new(left, middle), entry);
            }
        } else {
            let between = PAD * 2.5;
            #[allow(clippy::cast_precision_loss)]
            let whole: f64 = widths.iter().sum::<f64>() + between * (entries.len() as f64 - 1.0);
            let middle = if side == LegendSide::Top {
                area.y0 += tall + PAD * 2.0;
                area.y0 - PAD * 2.0 - tall / 2.0
            } else {
                area.y1 -= tall + PAD * 2.0;
                area.y1 + PAD * 2.0 + tall / 2.0
            };
            let mut left = area.center().x - whole / 2.0;
            for (entry, width) in widths.iter().enumerate() {
                swatch(self, Point::new(left, middle), entry);
                left += width + between;
            }
        }
        area
    }

    /// Draws a surface from above: the categories across, the series up
    /// the side, and the height between them in bands of colour.
    fn surface(
        &mut self,
        group: &ChartGroup,
        area: Rect,
        onto: Affine,
        (ink, font): (Color, Option<&str>),
    ) {
        /// How many pieces each way the space between four values is
        /// coloured in.
        const PIECES: usize = 24;
        let scale = surface_scale(group);
        let across = group
            .series
            .iter()
            .map(|series| series.values.len())
            .max()
            .unwrap_or(0);
        let up = group.series.len();
        if across == 0 || up == 0 {
            return;
        }
        let categories: Vec<Layout<u32>> = (0..across)
            .map(|slot| {
                let name = group
                    .series
                    .iter()
                    .find_map(|series| series.categories.get(slot));
                self.words(name.map_or("", String::as_str), WORDS, false, font)
            })
            .collect();
        let names: Vec<Layout<u32>> = group
            .series
            .iter()
            .map(|series| self.words(&series.name, WORDS, false, font))
            .collect();
        let beside = names
            .iter()
            .map(|name| f64::from(name.width()))
            .fold(0.0, f64::max)
            .min(area.width() / 3.0);
        let below = categories
            .iter()
            .map(|name| f64::from(name.height()))
            .fold(0.0, f64::max);
        let within = Rect::new(
            area.x0 + beside + PAD,
            area.y0 + PAD,
            area.x1 - PAD,
            area.y1 - below - PAD,
        );
        if within.width() < 8.0 || within.height() < 8.0 {
            return;
        }
        let height = |slot: usize, row: usize| {
            let series = &group.series[row.min(up - 1)];
            let value = series.values.get(slot.min(across - 1)).copied().flatten();
            value.unwrap_or(scale.low)
        };
        // A lone row or column is a strip as wide as the plot.
        let (columns, rows) = ((across - 1).max(1), (up - 1).max(1));
        #[allow(clippy::cast_precision_loss)]
        let (wide, tall) = (
            within.width() / (columns * PIECES) as f64,
            within.height() / (rows * PIECES) as f64,
        );
        let last = scale.marks().len().saturating_sub(2);
        // The band at one piece: its four nearest values, mixed by how
        // near each is.
        let band_at = |x: usize, y: usize| {
            let (column, row) = (x / PIECES, y / PIECES);
            #[allow(clippy::cast_precision_loss)]
            let (s, t) = (
                ((x % PIECES) as f64 + 0.5) / PIECES as f64,
                ((y % PIECES) as f64 + 0.5) / PIECES as f64,
            );
            let near = height(column, row) + (height(column + 1, row) - height(column, row)) * s;
            let far = height(column, row + 1)
                + (height(column + 1, row + 1) - height(column, row + 1)) * s;
            let value = near + (far - near) * t;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let band = ((value - scale.low) / scale.step).floor().max(0.0) as usize;
            band.min(last)
        };
        // Line by line from the bottom, where the first series is, each
        // run of one band as one piece, so no seams show.
        for y in 0..rows * PIECES {
            #[allow(clippy::cast_precision_loss)]
            let bottom = within.y1 - y as f64 * tall;
            let mut from = 0;
            for x in 1..=columns * PIECES {
                let band = band_at(from, y);
                if x < columns * PIECES && band_at(x, y) == band {
                    continue;
                }
                #[allow(clippy::cast_precision_loss)]
                let run = Rect::new(
                    within.x0 + from as f64 * wide,
                    // Up under the next line too: that one covers it.
                    (bottom - tall * 2.0).max(within.y0),
                    within.x0 + x as f64 * wide,
                    bottom,
                );
                let fill = band_colour(group, band);
                self.scene.fill(Fill::NonZero, onto, fill, None, &run);
                from = x;
            }
        }
        let edge = Stroke::new(0.75);
        self.scene
            .stroke(&edge, onto, ink.with_alpha(0.5), None, &within);
        self.surface_names((&categories, &names), within, onto, ink);
    }

    /// Writes a surface's categories under it and its series beside it.
    fn surface_names(
        &mut self,
        (categories, names): (&[Layout<u32>], &[Layout<u32>]),
        within: Rect,
        onto: Affine,
        ink: Color,
    ) {
        let (across, up) = (categories.len(), names.len());
        #[allow(clippy::cast_precision_loss)]
        for (slot, name) in categories.iter().enumerate() {
            let along = if across > 1 {
                slot as f64 / (across - 1) as f64
            } else {
                0.5
            };
            let at = Point::new(within.x0 + along * within.width(), within.y1 + PAD / 2.0);
            // The first and last keep inside the graph.
            let anchor = if across > 1 { along } else { 0.5 };
            self.write(name, at, (anchor, 0.0), onto, ink);
        }
        #[allow(clippy::cast_precision_loss)]
        for (row, name) in names.iter().enumerate() {
            let along = if up > 1 {
                row as f64 / (up - 1) as f64
            } else {
                0.5
            };
            let at = Point::new(within.x0 - PAD, within.y1 - along * within.height());
            self.write(name, at, (1.0, 1.0 - along), onto, ink);
        }
    }

    /// Draws a pie, or a ring when it has a `hole`, of a group's first
    /// series.
    fn pie(
        &mut self,
        group: &ChartGroup,
        hole: f64,
        area: Rect,
        onto: Affine,
        (ink, font): (Color, Option<&str>),
    ) {
        let Some(series) = group.series.first() else {
            return;
        };
        let sizes: Vec<f64> = series
            .values
            .iter()
            .map(|value| value.unwrap_or(0.0).abs())
            .collect();
        let whole: f64 = sizes.iter().sum();
        let radius = area.width().min(area.height()) / 2.0 - 2.0;
        if whole <= 0.0 || radius <= 0.0 {
            return;
        }
        let centre = area.center();
        // From the top, the way a clock's hands go.
        let mut from = -FRAC_PI_2;
        for (slot, size) in sizes.iter().enumerate() {
            let sweep = size / whole * TAU;
            if sweep <= 0.0 {
                continue;
            }
            let outer = Arc::new(centre, (radius, radius), from, sweep, 0.0);
            let mut slice = BezPath::new();
            let start = centre + radius * kurbo_unit(from);
            slice.move_to(start);
            slice.extend(outer.append_iter(0.05));
            if hole > 0.0 {
                let inside = radius * hole;
                slice.line_to(centre + inside * kurbo_unit(from + sweep));
                let inner = Arc::new(centre, (inside, inside), from + sweep, -sweep, 0.0);
                slice.extend(inner.append_iter(0.05));
            } else {
                slice.line_to(centre);
            }
            slice.close_path();
            let fill = colour(series.colour_at(slot));
            self.scene.fill(Fill::NonZero, onto, fill, None, &slice);
            self.scene
                .stroke(&Stroke::new(1.0), onto, Color::WHITE, None, &slice);
            if group.labels {
                let text = if group.percent {
                    format!("{:.0}%", size / whole * 100.0)
                } else {
                    plain(*size)
                };
                let layout = self.words(&text, WORDS, false, font);
                let out = radius
                    * if hole > 0.0 {
                        f64::midpoint(1.0, hole)
                    } else {
                        0.65
                    };
                let at = centre + out * kurbo_unit(from + sweep / 2.0);
                self.write(&layout, at, (0.5, 0.5), onto, over(fill, ink));
            }
            from += sweep;
        }
    }

    /// Draws a pie with some of its slices drawn again beside it, as a
    /// smaller pie or a bar: in the pie they are one slice, which faces
    /// the second, and two lines join them.
    fn pie_beside(
        &mut self,
        group: &ChartGroup,
        beside: &opal_pptx::Beside,
        area: Rect,
        onto: Affine,
        (ink, font): (Color, Option<&str>),
    ) {
        let Some(series) = group.series.first() else {
            return;
        };
        let size = |slot: &usize| {
            series
                .values
                .get(*slot)
                .copied()
                .flatten()
                .unwrap_or(0.0)
                .abs()
        };
        let moved: Vec<usize> = beside.slices.clone();
        let kept: Vec<usize> = (0..series.values.len())
            .filter(|slot| !moved.contains(slot))
            .collect();
        let together: f64 = moved.iter().map(size).sum();
        let whole = together + kept.iter().map(size).sum::<f64>();
        // The pie on the left, the second on the right, a gap between.
        let radius = (area.height() / 2.0).min(area.width() * 0.26) - 2.0;
        let second = (radius * beside.size).min(area.width() * 0.2);
        if whole <= 0.0 || together <= 0.0 || radius <= 0.0 || second <= 0.0 {
            return;
        }
        let centre = Point::new(area.x0 + area.width() * 0.29, area.center().y);
        let other = Point::new(area.x0 + area.width() * 0.77, area.center().y);
        let label = |size: f64| {
            if group.percent {
                format!("{:.0}%", size / whole * 100.0)
            } else {
                plain(size)
            }
        };
        // The slice that stands for the second faces it; the others
        // follow it round, the way a clock's hands go.
        let facing = together / whole * TAU;
        let mut from = facing / 2.0;
        let stands = series.colour_at(series.values.len());
        let slices = kept
            .iter()
            .map(|slot| (size(slot), series.colour_at(*slot)))
            .chain([(together, stands)]);
        for (size, fill) in slices {
            let sweep = size / whole * TAU;
            if sweep > 0.0 {
                let words = group.labels.then(|| label(size));
                let slice = (from, sweep, colour(fill));
                self.slice(centre, radius, slice, words.as_deref(), onto, (ink, font));
            }
            from += sweep;
        }
        // The lines from the slice's corners to the second's top and
        // bottom.
        let half = if beside.bar { second * 0.45 } else { 0.0 };
        for side in [-1.0, 1.0] {
            let corner = centre + radius * kurbo_unit(side * facing / 2.0);
            let to = Point::new(other.x - half, other.y + side * second);
            let line = Line::new(corner, to);
            let grey = ink.with_alpha(0.5);
            self.scene
                .stroke(&Stroke::new(1.0), onto, grey, None, &line);
        }
        if beside.bar {
            // One bar, its pieces stacked from the top.
            let mut top = other.y - second;
            for slot in &moved {
                let tall = size(slot) / together * second * 2.0;
                let piece = Rect::new(other.x - half, top, other.x + half, top + tall);
                let fill = colour(series.colour_at(*slot));
                self.scene.fill(Fill::NonZero, onto, fill, None, &piece);
                self.scene
                    .stroke(&Stroke::new(1.0), onto, Color::WHITE, None, &piece);
                if group.labels && tall > 0.0 {
                    let layout = self.words(&label(size(slot)), WORDS, false, font);
                    self.write(&layout, piece.center(), (0.5, 0.5), onto, over(fill, ink));
                }
                top += tall;
            }
            return;
        }
        let mut from = -FRAC_PI_2;
        for slot in &moved {
            let sweep = size(slot) / together * TAU;
            if sweep > 0.0 {
                let words = group.labels.then(|| label(size(slot)));
                let slice = (from, sweep, colour(series.colour_at(*slot)));
                self.slice(other, second, slice, words.as_deref(), onto, (ink, font));
            }
            from += sweep;
        }
    }

    /// Draws one slice of a whole pie, from an angle round by a sweep,
    /// with `words` written on it.
    fn slice(
        &mut self,
        centre: Point,
        radius: f64,
        (from, sweep, fill): (f64, f64, Color),
        words: Option<&str>,
        onto: Affine,
        (ink, font): (Color, Option<&str>),
    ) {
        let mut slice = BezPath::new();
        slice.move_to(centre + radius * kurbo_unit(from));
        slice.extend(Arc::new(centre, (radius, radius), from, sweep, 0.0).append_iter(0.05));
        // A slice that is the whole pie has no edges to its middle.
        if sweep < TAU - 1e-6 {
            slice.line_to(centre);
        }
        slice.close_path();
        self.scene.fill(Fill::NonZero, onto, fill, None, &slice);
        self.scene
            .stroke(&Stroke::new(1.0), onto, Color::WHITE, None, &slice);
        if let Some(words) = words {
            let layout = self.words(words, WORDS, false, font);
            let at = centre + radius * 0.65 * kurbo_unit(from + sweep / 2.0);
            self.write(&layout, at, (0.5, 0.5), onto, over(fill, ink));
        }
    }

    /// Draws a graph with axes: bars, lines, areas and points.
    fn plotted(&mut self, chart: &Chart, area: Rect, onto: Affine) {
        let ink = colour(chart.text);
        let font = chart.font.as_deref();
        let scatter = chart
            .groups
            .iter()
            .all(|group| matches!(group.kind, ChartKind::Scatter | ChartKind::Bubble));
        let across = chart
            .groups
            .iter()
            .any(|group| matches!(group.kind, ChartKind::Bar { across: true, .. }));
        let slots = chart
            .groups
            .iter()
            .flat_map(|group| &group.series)
            .map(|series| series.values.len().max(series.categories.len()))
            .max()
            .unwrap_or(0)
            .max(1);
        let scale = value_scale(chart, slots);
        // The other axis: the categories' names, or for points the
        // values across.
        let xs = scatter.then(|| {
            let all = chart
                .groups
                .iter()
                .flat_map(|group| &group.series)
                .flat_map(|series| series.xs.iter().flatten().copied());
            let (low, high) = all.fold((f64::MAX, f64::MIN), |(low, high), x| {
                (low.min(x), high.max(x))
            });
            Scale::round(low, high, false)
        });
        let names: Vec<String> = match xs {
            Some(xs) => xs.marks().into_iter().map(|mark| xs.name(mark)).collect(),
            None => (0..slots)
                .map(|slot| {
                    chart
                        .groups
                        .iter()
                        .flat_map(|group| &group.series)
                        .find_map(|series| {
                            series.categories.get(slot).filter(|name| !name.is_empty())
                        })
                        .cloned()
                        .unwrap_or_else(|| (slot + 1).to_string())
                })
                .collect(),
        };
        let names: Vec<Layout<u32>> = names
            .iter()
            .map(|name| self.words(name, WORDS, false, font))
            .collect();
        let marks: Vec<(f64, Layout<u32>)> = scale
            .marks()
            .into_iter()
            .map(|mark| (mark, self.words(&scale.name(mark), WORDS, false, font)))
            .collect();
        let widest = |all: &mut dyn Iterator<Item = &Layout<u32>>| {
            all.map(|layout| f64::from(layout.width()))
                .fold(0.0, f64::max)
        };
        let tall = marks
            .first()
            .map_or(WORDS, |(_, layout)| f64::from(layout.height()));
        // The words down the left side, and those along the bottom.
        let (beside, below): (f64, f64) = if across {
            (widest(&mut names.iter()), tall)
        } else {
            (widest(&mut marks.iter().map(|(_, layout)| layout)), tall)
        };
        let within = Rect::new(
            area.x0 + beside.min(area.width() / 2.0) + PAD,
            area.y0 + tall / 2.0,
            area.x1 - PAD,
            area.y1 - below - PAD,
        );
        if within.width() < 4.0 || within.height() < 4.0 {
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        let plot = Plot {
            within,
            scale,
            across,
            slots: if scatter { 1.0 } else { slots as f64 },
        };
        self.axes(&plot, &marks, &names, xs.is_some(), onto, ink);
        for group in &chart.groups {
            self.group(group, xs.unwrap_or(scale), &plot, onto, (ink, font));
        }
    }

    /// Draws one kind of plot over a graph's axes; `xs` is the scale
    /// across, for points.
    fn group(
        &mut self,
        group: &ChartGroup,
        xs: Scale,
        plot: &Plot,
        onto: Affine,
        (ink, font): (Color, Option<&str>),
    ) {
        match group.kind {
            ChartKind::Bar { stacking, .. } => {
                self.bars(group, stacking, plot, onto, (ink, font));
            }
            ChartKind::Area { stacking } => {
                self.lines(group, stacking, true, plot, onto, (ink, font));
            }
            ChartKind::Line { stacking } => {
                self.lines(group, stacking, false, plot, onto, (ink, font));
            }
            ChartKind::Scatter => self.points(group, xs, plot, onto),
            ChartKind::Bubble => self.bubbles(group, xs, plot, onto),
            ChartKind::Stock => self.stock(group, plot, onto, ink),
            ChartKind::Pie { .. } | ChartKind::Radar { .. } | ChartKind::Surface => {}
        }
    }

    /// Draws a plot's grid lines, its base line and the words on its two
    /// axes. `marked` is whether the other axis has marks of its own,
    /// spread from end to end, in place of a name to each category.
    fn axes(
        &mut self,
        plot: &Plot,
        marks: &[(f64, Layout<u32>)],
        names: &[Layout<u32>],
        marked: bool,
        onto: Affine,
        ink: Color,
    ) {
        let within = plot.within;
        let faint = ink.multiply_alpha(0.15);
        let thin = Stroke::new(0.75);
        for (mark, layout) in marks {
            let (from, to) = (plot.point(0.0, *mark), plot.point(plot.slots, *mark));
            self.scene
                .stroke(&thin, onto, faint, None, &Line::new(from, to));
            if plot.across {
                let at = Point::new(from.x, within.y1 + PAD);
                self.write(layout, at, (0.5, 0.0), onto, ink);
            } else {
                let at = Point::new(within.x0 - PAD, from.y);
                self.write(layout, at, (1.0, 0.5), onto, ink);
            }
        }
        let base = plot.base();
        let line = Line::new(plot.point(0.0, base), plot.point(plot.slots, base));
        self.scene
            .stroke(&thin, onto, ink.multiply_alpha(0.45), None, &line);
        // Names too wide for their share of the axis are thinned out.
        #[allow(clippy::cast_precision_loss)]
        let count = names.len().max(1) as f64;
        let room = if plot.across {
            within.height()
        } else {
            within.width()
        } / count;
        let needed = names
            .iter()
            .map(|name| {
                f64::from(if plot.across {
                    name.height()
                } else {
                    name.width()
                })
            })
            .fold(1.0, f64::max);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let every = ((needed + 4.0) / room).ceil().max(1.0) as usize;
        for (slot, name) in names.iter().enumerate().step_by(every) {
            #[allow(clippy::cast_precision_loss)]
            let place = if marked {
                slot as f64 / (count - 1.0).max(1.0) * plot.slots
            } else {
                slot as f64 + 0.5
            };
            let at = plot.point(place, plot.scale.low);
            if plot.across {
                self.write(
                    name,
                    Point::new(within.x0 - PAD, at.y),
                    (1.0, 0.5),
                    onto,
                    ink,
                );
            } else {
                self.write(
                    name,
                    Point::new(at.x, within.y1 + PAD),
                    (0.5, 0.0),
                    onto,
                    ink,
                );
            }
        }
    }

    /// Draws a group's bars.
    fn bars(
        &mut self,
        group: &ChartGroup,
        stacking: Stacking,
        plot: &Plot,
        onto: Affine,
        (ink, font): (Color, Option<&str>),
    ) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let slots = plot.slots as usize;
        let spans = stacked(&group.series, slots, stacking);
        // The gap between categories is one and a half bars wide.
        #[allow(clippy::cast_precision_loss)]
        let beside = if stacking == Stacking::None {
            group.series.len() as f64
        } else {
            1.0
        };
        let wide = 1.0 / (beside + 1.5);
        for (place, (series, spans)) in group.series.iter().zip(&spans).enumerate() {
            for (slot, span) in spans.iter().enumerate() {
                let Some((from, to)) = *span else {
                    continue;
                };
                #[allow(clippy::cast_precision_loss)]
                let start = slot as f64
                    + wide * 0.75
                    + if stacking == Stacking::None {
                        wide * place as f64
                    } else {
                        0.0
                    };
                let from = if stacking == Stacking::None {
                    plot.base()
                } else {
                    from
                };
                let bar = Rect::from_points(plot.point(start, from), plot.point(start + wide, to));
                let fill = colour(series.colour_at(slot));
                self.scene.fill(Fill::NonZero, onto, fill, None, &bar);
                if group.labels {
                    let value = series.values.get(slot).copied().flatten().unwrap_or(0.0);
                    let layout = self.words(&plain(value), WORDS - 1.5, false, font);
                    let end = plot.point(start + wide / 2.0, to);
                    if stacking != Stacking::None {
                        self.write(&layout, bar.center(), (0.5, 0.5), onto, over(fill, ink));
                    } else if plot.across {
                        self.write(
                            &layout,
                            Point::new(end.x + 3.0, end.y),
                            (0.0, 0.5),
                            onto,
                            ink,
                        );
                    } else {
                        self.write(
                            &layout,
                            Point::new(end.x, end.y - 2.0),
                            (0.5, 1.0),
                            onto,
                            ink,
                        );
                    }
                }
            }
        }
    }

    /// Draws a group's lines, or its areas when `filled`.
    fn lines(
        &mut self,
        group: &ChartGroup,
        stacking: Stacking,
        filled: bool,
        plot: &Plot,
        onto: Affine,
        (ink, font): (Color, Option<&str>),
    ) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let slots = plot.slots as usize;
        let spans = stacked(&group.series, slots, stacking);
        // An area reaches from the first category's mark to the last's;
        // a line's points sit in the middle of each category.
        #[allow(clippy::cast_precision_loss)]
        let place = |slot: usize| {
            if filled && slots > 1 {
                slot as f64 / (slots as f64 - 1.0) * slots as f64
            } else {
                slot as f64 + 0.5
            }
        };
        // The last series first, so the first is in front.
        for (series, spans) in group.series.iter().zip(&spans).rev() {
            let shade = colour(series.colour);
            // Each unbroken stretch of values.
            for stretch in spans
                .iter()
                .enumerate()
                .collect::<Vec<_>>()
                .split(|(_, span)| span.is_none())
                .filter(|stretch| !stretch.is_empty())
            {
                let ends = stretch
                    .iter()
                    .filter_map(|(slot, span)| Some((*slot, (**span)?)));
                let tops: Vec<Point> = ends
                    .clone()
                    .map(|(slot, (_, to))| plot.point(place(slot), to))
                    .collect();
                let mut path = BezPath::new();
                for (at, top) in tops.iter().enumerate() {
                    if at == 0 {
                        path.move_to(*top);
                    } else {
                        path.line_to(*top);
                    }
                }
                if filled {
                    for (slot, (from, _)) in ends.clone().collect::<Vec<_>>().into_iter().rev() {
                        let from = if stacking == Stacking::None {
                            plot.base()
                        } else {
                            from
                        };
                        path.line_to(plot.point(place(slot), from));
                    }
                    path.close_path();
                    self.scene.fill(Fill::NonZero, onto, shade, None, &path);
                    continue;
                }
                if series.joined {
                    let pen = Stroke::new(2.25)
                        .with_join(vello::kurbo::Join::Round)
                        .with_caps(vello::kurbo::Cap::Round);
                    self.scene.stroke(&pen, onto, shade, None, &path);
                }
                for (top, (slot, _)) in tops.iter().zip(ends.clone()) {
                    if series.markers {
                        self.scene
                            .fill(Fill::NonZero, onto, shade, None, &Circle::new(*top, 3.0));
                    }
                    if group.labels {
                        let value = series.values.get(slot).copied().flatten().unwrap_or(0.0);
                        let layout = self.words(&plain(value), WORDS - 1.5, false, font);
                        self.write(
                            &layout,
                            Point::new(top.x, top.y - 4.0),
                            (0.5, 1.0),
                            onto,
                            ink,
                        );
                    }
                }
            }
        }
    }

    /// Draws a group's points, each at its own x on the scale `xs`.
    fn points(&mut self, group: &ChartGroup, xs: Scale, plot: &Plot, onto: Affine) {
        for series in &group.series {
            let shade = colour(series.colour);
            let at: Vec<Point> = series
                .values
                .iter()
                .enumerate()
                .filter_map(|(slot, value)| {
                    // With no x of its own, a point is at its place.
                    #[allow(clippy::cast_precision_loss)]
                    let x = series
                        .xs
                        .get(slot)
                        .copied()
                        .flatten()
                        .unwrap_or(slot as f64 + 1.0);
                    Some(plot.point(xs.along(x), (*value)?))
                })
                .collect();
            if series.joined && at.len() > 1 {
                let mut path = BezPath::new();
                path.move_to(at[0]);
                for point in &at[1..] {
                    path.line_to(*point);
                }
                self.scene
                    .stroke(&Stroke::new(1.5), onto, shade, None, &path);
            }
            if series.markers || !series.joined {
                for point in at {
                    self.scene
                        .fill(Fill::NonZero, onto, shade, None, &Circle::new(point, 3.5));
                }
            }
        }
    }
}

/// The step out from a circle's centre at an angle.
/// The values a surface's bands divide, from its lowest to its highest.
fn surface_scale(group: &ChartGroup) -> Scale {
    let values = group
        .series
        .iter()
        .flat_map(|series| series.values.iter().flatten().copied());
    let (low, high) = values.fold((f64::MAX, f64::MIN), |(low, high), value| {
        (low.min(value), high.max(value))
    });
    Scale::round(low, high, false)
}

/// The colour of one of a surface's bands of values, from the lowest.
fn band_colour(group: &ChartGroup, band: usize) -> Color {
    match group.bands.len() {
        0 => Color::from_rgb8(128, 128, 128),
        many => colour(group.bands[band % many]),
    }
}

fn kurbo_unit(angle: f64) -> vello::kurbo::Vec2 {
    vello::kurbo::Vec2::new(angle.cos(), angle.sin())
}

/// The value axis that takes in everything a graph plots over `slots`
/// categories.
fn value_scale(chart: &Chart, slots: usize) -> Scale {
    let mut ends = (f64::MAX, f64::MIN);
    let mut from_zero = false;
    let mut shares = true;
    for group in &chart.groups {
        let stacking = match group.kind {
            ChartKind::Bar { stacking, .. } | ChartKind::Area { stacking } => {
                from_zero = true;
                stacking
            }
            ChartKind::Line { stacking } => stacking,
            ChartKind::Scatter
            | ChartKind::Bubble
            | ChartKind::Stock
            | ChartKind::Pie { .. }
            | ChartKind::Radar { .. }
            | ChartKind::Surface => Stacking::None,
        };
        shares &= stacking == Stacking::Percent;
        for (_, to) in stacked(&group.series, slots, stacking)
            .into_iter()
            .flatten()
            .flatten()
        {
            ends = (ends.0.min(to), ends.1.max(to));
        }
    }
    if shares && ends.0 >= 0.0 {
        Scale::SHARES
    } else {
        Scale::round(ends.0, ends.1, from_zero)
    }
}
