//! Boxes placed by hand on one slide: the maths behind dragging and
//! resizing a custom slide's text boxes, and how the place is stored.
//!
//! Everything here is in fractions of the slide (0 the left or top edge,
//! 1 the right or bottom), never pixels, so a box keeps its place on a
//! screen of any shape. A box placed by hand is kept as a frame change
//! on that slide ([`Placed::frame`]): its area is the whole slide, and
//! each axis starts at the box's edge and is as long as the box.

use serde_json::{Value, json};

use super::geometry::{Rect, Size};

/// The smallest a box may be across or down, as a fraction of the slide.
pub const SMALLEST: f64 = 0.02;

/// A box on a slide, as fractions of the slide's width (`x`, `w`) and
/// height (`y`, `h`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Placed {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl Placed {
    /// A box.
    #[must_use]
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    /// The box `rect` (in pixels) covers on a slide of `canvas`.
    #[must_use]
    pub fn of(rect: Rect, canvas: Size) -> Self {
        let across = canvas.width.max(f64::MIN_POSITIVE);
        let down = canvas.height.max(f64::MIN_POSITIVE);
        Self {
            x: rect.x / across,
            y: rect.y / down,
            w: rect.width / across,
            h: rect.height / down,
        }
    }

    /// The box in pixels on a slide of `canvas`.
    #[must_use]
    pub fn rect(self, canvas: Size) -> Rect {
        Rect::new(
            self.x * canvas.width,
            self.y * canvas.height,
            self.w * canvas.width,
            self.h * canvas.height,
        )
    }

    /// Right edge.
    #[must_use]
    pub fn right(self) -> f64 {
        self.x + self.w
    }

    /// Bottom edge.
    #[must_use]
    pub fn bottom(self) -> f64 {
        self.y + self.h
    }

    /// Whether the point (`x`, `y`) is inside the box.
    #[must_use]
    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }

    /// The box with each value rounded to four places, as it is stored.
    #[must_use]
    pub fn rounded(self) -> Self {
        let r = |v: f64| (v * 10_000.0).round() / 10_000.0;
        Self::new(r(self.x), r(self.y), r(self.w), r(self.h))
    }

    /// The change to a layer (as `theme.change_layer` and an item's
    /// changes write one) that puts it in this box on a slide of any
    /// shape. Every part of each axis is set, so nothing the theme sets
    /// for the layer (its margins, its limits on size) moves it.
    #[must_use]
    pub fn frame(self) -> Value {
        let placed = self.rounded();
        json!({"frame": {
            "area": "canvas",
            "x": {"anchor": "start", "start": placed.x, "end": 0, "size": placed.w, "min": 0, "max": 1},
            "y": {"anchor": "start", "start": placed.y, "end": 0, "size": placed.h, "min": 0, "max": 1},
        }})
    }

    /// The change to a layer that takes away a frame placed on a slide, so
    /// the layer is where the theme (or a wider change) puts it again.
    #[must_use]
    pub fn reset() -> Value {
        json!({"frame": null})
    }
}

/// Which handle of a box is held: its corners and the middles of its
/// edges, clockwise from the top left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    /// Top-left corner.
    TopLeft,
    /// Middle of the top edge.
    Top,
    /// Top-right corner.
    TopRight,
    /// Middle of the right edge.
    Right,
    /// Bottom-right corner.
    BottomRight,
    /// Middle of the bottom edge.
    Bottom,
    /// Bottom-left corner.
    BottomLeft,
    /// Middle of the left edge.
    Left,
}

impl Handle {
    /// Every handle, in the order of their numbers.
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    /// The handle numbered `number` (0 the top-left corner, clockwise).
    #[must_use]
    pub fn from_number(number: i32) -> Option<Self> {
        usize::try_from(number)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
    }

    /// Its number: 0 for the top-left corner, then clockwise.
    #[must_use]
    pub fn number(self) -> i32 {
        Self::ALL
            .iter()
            .position(|h| *h == self)
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(0)
    }

    /// Where it is on the box, across and down: 0, 0.5 or 1.
    #[must_use]
    pub const fn place(self) -> (f64, f64) {
        match self {
            Self::TopLeft => (0.0, 0.0),
            Self::Top => (0.5, 0.0),
            Self::TopRight => (1.0, 0.0),
            Self::Right => (1.0, 0.5),
            Self::BottomRight => (1.0, 1.0),
            Self::Bottom => (0.5, 1.0),
            Self::BottomLeft => (0.0, 1.0),
            Self::Left => (0.0, 0.5),
        }
    }

    const fn is_corner(self) -> bool {
        matches!(
            self,
            Self::TopLeft | Self::TopRight | Self::BottomRight | Self::BottomLeft
        )
    }
}

/// What a drag holds: the whole box, or one of its handles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grab {
    /// The box, to move it.
    Move,
    /// A handle, to resize it.
    Handle(Handle),
}

impl Grab {
    /// The grab numbered `number`: 0 to 7 the handles (as
    /// [`Handle::number`]), 8 the box itself.
    #[must_use]
    pub fn from_number(number: i32) -> Option<Self> {
        if number == 8 {
            Some(Self::Move)
        } else {
            Handle::from_number(number).map(Self::Handle)
        }
    }

    /// Its number: 0 to 7 a handle, 8 the box.
    #[must_use]
    pub fn number(self) -> i32 {
        match self {
            Self::Move => 8,
            Self::Handle(handle) => handle.number(),
        }
    }
}

/// The keys held while dragging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Keys {
    /// Shift: a resize keeps the box's shape.
    pub keep_shape: bool,
    /// Alt or Option: a resize grows or shrinks from the box's centre.
    pub from_centre: bool,
    /// Command or Ctrl: no snapping.
    pub free: bool,
}

/// One axis of a resize: where the held edge of a box from `start` to
/// `end` goes after moving by `delta`, with `side` 0 for the start edge, 1
/// for the end edge and 0.5 for neither. Returns the new start and end.
fn resize_axis((start, end): (f64, f64), side: f64, delta: f64, from_centre: bool) -> (f64, f64) {
    if side < 0.25 {
        let start = start + delta;
        let end = if from_centre { end - delta } else { end };
        (start, end)
    } else if side > 0.75 {
        let end = end + delta;
        let start = if from_centre { start - delta } else { start };
        (start, end)
    } else {
        (start, end)
    }
}

/// Where a box of `length` goes along one axis, kept against the edge
/// that stays still: the start edge when the end is held (`side` 1), the
/// end edge when the start is (`side` 0), else the middle of `was`.
fn keep_axis(was: (f64, f64), side: f64, length: f64, from_centre: bool) -> f64 {
    if from_centre || (0.25..=0.75).contains(&side) {
        f64::midpoint(was.0, was.1) - length / 2.0
    } else if side > 0.75 {
        was.0
    } else {
        was.1 - length
    }
}

/// The box `start` after a drag of (`dx`, `dy`) (fractions of the slide)
/// holding `grab`, with `keys` held: moved, or resized from the held
/// handle. A moved box stays on the slide; a resized one is never smaller
/// than [`SMALLEST`] and its edges stay on the slide.
#[must_use]
pub fn drag(start: Placed, grab: Grab, dx: f64, dy: f64, keys: Keys) -> Placed {
    let handle = match grab {
        Grab::Move => {
            return Placed {
                x: (start.x + dx).clamp(0.0, (1.0 - start.w).max(0.0)),
                y: (start.y + dy).clamp(0.0, (1.0 - start.h).max(0.0)),
                ..start
            };
        }
        Grab::Handle(handle) => handle,
    };
    let (sx, sy) = handle.place();
    let was_x = (start.x, start.right());
    let was_y = (start.y, start.bottom());
    let (left, right) = resize_axis(was_x, sx, dx, keys.from_centre);
    let (top, bottom) = resize_axis(was_y, sy, dy, keys.from_centre);
    let mut w = (right - left).max(SMALLEST);
    let mut h = (bottom - top).max(SMALLEST);
    if keys.keep_shape && start.w > 0.0 && start.h > 0.0 {
        let shape = start.w / start.h;
        if handle.is_corner() {
            // The edge moved further, for its size, leads.
            let across = w / start.w;
            let down = h / start.h;
            let scale = if (across - 1.0).abs() >= (down - 1.0).abs() {
                across
            } else {
                down
            };
            w = (start.w * scale).max(SMALLEST);
            h = w / shape;
        } else if (0.25..=0.75).contains(&sx) {
            w = h * shape;
        } else {
            h = w / shape;
        }
    }
    // Never larger than the slide.
    w = w.min(1.0);
    h = h.min(1.0);
    let x = keep_axis(was_x, sx, w, keys.from_centre);
    let y = keep_axis(was_y, sy, h, keys.from_centre);
    // The edges stay on the slide: a box past an edge shrinks to it.
    let fit = |begin: f64, length: f64| {
        let begin_on = begin.max(0.0);
        let end_on = (begin + length).min(1.0);
        (begin_on, (end_on - begin_on).max(SMALLEST))
    };
    let (x, w) = fit(x, w);
    let (y, h) = fit(y, h);
    Placed { x, y, w, h }
}

/// The lines a box snaps to: across (`x`, vertical lines) and down (`y`,
/// horizontal lines), as fractions of the slide.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Targets {
    /// Lines across the slide's width (vertical lines).
    pub x: Vec<f64>,
    /// Lines down the slide's height (horizontal lines).
    pub y: Vec<f64>,
}

impl Targets {
    /// The lines a box snaps to on a slide with the safe area `safe`
    /// (`None` for none) and the other boxes `others`: the slide's centre
    /// lines, the safe area's edges, and the other boxes' edges and
    /// centres.
    #[must_use]
    pub fn new(safe: Option<Placed>, others: &[Placed]) -> Self {
        let mut x = vec![0.5];
        let mut y = vec![0.5];
        if let Some(safe) = safe {
            x.extend([safe.x, safe.right()]);
            y.extend([safe.y, safe.bottom()]);
        }
        for other in others {
            x.extend([other.x, other.x + other.w / 2.0, other.right()]);
            y.extend([other.y, other.y + other.h / 2.0, other.bottom()]);
        }
        let tidy = |list: &mut Vec<f64>| {
            list.sort_by(f64::total_cmp);
            list.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        };
        tidy(&mut x);
        tidy(&mut y);
        Self { x, y }
    }
}

/// The guide lines shown while a box sits on lines it snapped to, as
/// fractions of the slide.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Guides {
    /// Vertical lines, across the slide's width.
    pub x: Vec<f64>,
    /// Horizontal lines, down the slide's height.
    pub y: Vec<f64>,
}

/// How far the nearest target is from any of `edges`, if one is within
/// `reach`: the distance to move by.
fn nearest(edges: &[f64], targets: &[f64], reach: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for edge in edges {
        for target in targets {
            let gap = target - edge;
            if gap.abs() <= reach && best.is_none_or(|b| gap.abs() < b.abs()) {
                best = Some(gap);
            }
        }
    }
    best
}

/// The targets `edges` sit on.
fn touching(edges: &[f64], targets: &[f64]) -> Vec<f64> {
    targets
        .iter()
        .copied()
        .filter(|t| edges.iter().any(|e| (e - t).abs() < 1e-6))
        .collect()
}

/// The box a drag from `start` by (`dx`, `dy`) holding `grab` ends on,
/// snapped to `targets` within `reach` (fractions of the slide, across
/// and down: 6 pixels of the picture being dragged on), and the guides to
/// show. A move snaps the box's edges and centre; a resize snaps only the
/// edges it moves. With [`Keys::free`] nothing snaps.
#[must_use]
pub fn snapped(
    start: Placed,
    grab: Grab,
    (dx, dy): (f64, f64),
    keys: Keys,
    targets: &Targets,
    reach: (f64, f64),
) -> (Placed, Guides) {
    let free = drag(start, grab, dx, dy, keys);
    if keys.free {
        return (free, Guides::default());
    }
    let (sx, sy) = match grab {
        Grab::Move => (0.5, 0.5),
        Grab::Handle(handle) => handle.place(),
    };
    // The edges that move, across and down.
    let moving = |begin: f64, length: f64, side: f64| -> Vec<f64> {
        match grab {
            Grab::Move => vec![begin, begin + length / 2.0, begin + length],
            Grab::Handle(_) if side < 0.25 => vec![begin],
            Grab::Handle(_) if side > 0.75 => vec![begin + length],
            Grab::Handle(_) => Vec::new(),
        }
    };
    let shift_x = nearest(&moving(free.x, free.w, sx), &targets.x, reach.0).unwrap_or(0.0);
    let shift_y = nearest(&moving(free.y, free.h, sy), &targets.y, reach.1).unwrap_or(0.0);
    let mut placed = drag(start, grab, dx + shift_x, dy + shift_y, keys);
    // Keeping the shape, the edge that leads decides; the other follows.
    if keys.keep_shape && matches!(grab, Grab::Handle(_)) {
        let snapped_x = drag(start, grab, dx + shift_x, dy, keys);
        let snapped_y = drag(start, grab, dx, dy + shift_y, keys);
        placed = if shift_x.abs() > 0.0 && (shift_y.abs() == 0.0 || shift_x.abs() <= shift_y.abs())
        {
            snapped_x
        } else if shift_y.abs() > 0.0 {
            snapped_y
        } else {
            free
        };
    }
    let guides = Guides {
        x: touching(&moving(placed.x, placed.w, sx), &targets.x),
        y: touching(&moving(placed.y, placed.h, sy), &targets.y),
    };
    (placed, guides)
}

/// What is under the point (`x`, `y`) on a slide with `boxes` (bottom
/// first), `chosen` the box chosen: one of the chosen box's handles
/// (within `reach` across and down), else the topmost box there, to move.
/// Returns the box's index and what is held.
#[must_use]
pub fn hit(
    boxes: &[Placed],
    chosen: Option<usize>,
    (x, y): (f64, f64),
    reach: (f64, f64),
) -> Option<(usize, Grab)> {
    if let Some(i) = chosen
        && let Some(placed) = boxes.get(i)
    {
        // Corners before the middles of edges, so a small box's corners
        // stay easy to take.
        let order = [0, 2, 4, 6, 1, 3, 5, 7];
        for number in order {
            let Some(handle) = Handle::from_number(number) else {
                continue;
            };
            let (hx, hy) = handle.place();
            let at = (placed.x + placed.w * hx, placed.y + placed.h * hy);
            if (x - at.0).abs() <= reach.0 && (y - at.1).abs() <= reach.1 {
                return Some((i, Grab::Handle(handle)));
            }
        }
    }
    boxes
        .iter()
        .enumerate()
        .rev()
        .find(|(_, placed)| placed.contains(x, y))
        .map(|(i, _)| (i, Grab::Move))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Placed = Placed::new(0.2, 0.2, 0.4, 0.2);

    fn close(a: Placed, b: Placed) -> bool {
        [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
            .iter()
            .all(|(p, q)| (p - q).abs() < 1e-9)
    }

    #[test]
    fn a_placed_box_is_stored_as_fractions_of_the_slide() {
        let frame = Placed::new(0.123_456, 0.5, 0.25, 0.1).frame();
        assert_eq!(frame["frame"]["area"], "canvas");
        assert_eq!(frame["frame"]["x"]["anchor"], "start");
        assert_eq!(frame["frame"]["x"]["start"], 0.1235);
        assert_eq!(frame["frame"]["x"]["size"], 0.25);
        assert_eq!(frame["frame"]["y"]["start"], 0.5);
        assert_eq!(frame["frame"]["y"]["size"], 0.1);
        // The theme's own limits and margins can't move it.
        assert_eq!(frame["frame"]["x"]["end"], 0);
        assert_eq!(frame["frame"]["x"]["max"], 1);
        assert_eq!(Placed::reset(), json!({"frame": null}));
    }

    #[test]
    fn pixels_and_fractions_go_both_ways() {
        let canvas = Size::new(1920.0, 1080.0);
        let rect = Rect::new(192.0, 108.0, 960.0, 540.0);
        let placed = Placed::of(rect, canvas);
        assert!(close(placed, Placed::new(0.1, 0.1, 0.5, 0.5)));
        assert_eq!(placed.rect(canvas), rect);
    }

    #[test]
    fn moving_keeps_the_size_and_stays_on_the_slide() {
        let moved = drag(BOX, Grab::Move, 0.1, -0.05, Keys::default());
        assert!(close(moved, Placed::new(0.3, 0.15, 0.4, 0.2)));
        let past = drag(BOX, Grab::Move, 2.0, -2.0, Keys::default());
        assert!(close(past, Placed::new(0.6, 0.0, 0.4, 0.2)));
    }

    #[test]
    fn a_handle_moves_its_own_edges() {
        let keys = Keys::default();
        let right = drag(BOX, Grab::Handle(Handle::Right), 0.1, 0.3, keys);
        assert!(close(right, Placed::new(0.2, 0.2, 0.5, 0.2)), "{right:?}");
        let top_left = drag(BOX, Grab::Handle(Handle::TopLeft), 0.1, 0.05, keys);
        assert!(
            close(top_left, Placed::new(0.3, 0.25, 0.3, 0.15)),
            "{top_left:?}"
        );
        // Never smaller than the smallest box, kept against the still edge.
        let tiny = drag(BOX, Grab::Handle(Handle::Left), 0.9, 0.0, keys);
        assert!((tiny.w - SMALLEST).abs() < 1e-9 && (tiny.right() - BOX.right()).abs() < 1e-9);
        // An edge pulled past the slide's stops at it.
        let wide = drag(BOX, Grab::Handle(Handle::Right), 2.0, 0.0, keys);
        assert!((wide.right() - 1.0).abs() < 1e-9, "{wide:?}");
    }

    #[test]
    fn shift_keeps_the_shape_and_alt_resizes_from_the_centre() {
        let shape = Keys {
            keep_shape: true,
            ..Keys::default()
        };
        let corner = drag(BOX, Grab::Handle(Handle::BottomRight), 0.2, 0.0, shape);
        assert!((corner.w / corner.h - 2.0).abs() < 1e-9, "{corner:?}");
        assert!(close(corner, Placed::new(0.2, 0.2, 0.6, 0.3)), "{corner:?}");
        let edge = drag(BOX, Grab::Handle(Handle::Bottom), 0.0, 0.1, shape);
        assert!(close(edge, Placed::new(0.1, 0.2, 0.6, 0.3)), "{edge:?}");

        let centre = Keys {
            from_centre: true,
            ..Keys::default()
        };
        let grown = drag(BOX, Grab::Handle(Handle::Right), 0.05, 0.0, centre);
        assert!(close(grown, Placed::new(0.15, 0.2, 0.5, 0.2)), "{grown:?}");
        let both = Keys {
            keep_shape: true,
            from_centre: true,
            ..Keys::default()
        };
        let even = drag(BOX, Grab::Handle(Handle::TopLeft), -0.1, 0.0, both);
        assert!(close(even, Placed::new(0.1, 0.15, 0.6, 0.3)), "{even:?}");
    }

    #[test]
    fn targets_are_the_centre_the_safe_area_and_other_boxes() {
        let targets = Targets::new(
            Some(Placed::new(0.05, 0.05, 0.9, 0.9)),
            &[Placed::new(0.1, 0.7, 0.2, 0.1)],
        );
        for x in [0.05, 0.1, 0.2, 0.3, 0.5, 0.95] {
            assert!(targets.x.iter().any(|t| (t - x).abs() < 1e-9), "{x}");
        }
        for y in [0.05, 0.5, 0.7, 0.75, 0.8, 0.95] {
            assert!(targets.y.iter().any(|t| (t - y).abs() < 1e-9), "{y}");
        }
        assert!(targets.x.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn a_move_snaps_its_edges_and_centre_within_reach() {
        let targets = Targets::new(None, &[]);
        // The centre lands near the slide's centre: it snaps there.
        let start = Placed::new(0.1, 0.1, 0.4, 0.2);
        let (placed, guides) = snapped(
            start,
            Grab::Move,
            (0.195, 0.0),
            Keys::default(),
            &targets,
            (0.01, 0.01),
        );
        assert!((placed.x + placed.w / 2.0 - 0.5).abs() < 1e-9, "{placed:?}");
        assert_eq!(guides.x, [0.5]);
        assert_eq!(guides.y, Vec::<f64>::new());
        // Out of reach, it doesn't.
        let (placed, guides) = snapped(
            start,
            Grab::Move,
            (0.17, 0.0),
            Keys::default(),
            &targets,
            (0.01, 0.01),
        );
        assert!((placed.x - 0.27).abs() < 1e-9);
        assert_eq!(guides.x, Vec::<f64>::new());
        // Command or Ctrl turns snapping off.
        let free = Keys {
            free: true,
            ..Keys::default()
        };
        let (placed, guides) = snapped(
            start,
            Grab::Move,
            (0.195, 0.0),
            free,
            &targets,
            (0.01, 0.01),
        );
        assert!((placed.x - 0.295).abs() < 1e-9);
        assert_eq!(guides, Guides::default());
    }

    #[test]
    fn a_resize_snaps_the_edge_it_moves_to_another_box() {
        let other = Placed::new(0.1, 0.6, 0.62, 0.2);
        let targets = Targets::new(Some(Placed::new(0.035, 0.035, 0.93, 0.93)), &[other]);
        let (placed, guides) = snapped(
            BOX,
            Grab::Handle(Handle::Right),
            (0.115, 0.0),
            Keys::default(),
            &targets,
            (0.01, 0.01),
        );
        assert!((placed.right() - 0.72).abs() < 1e-9, "{placed:?}");
        assert!((placed.x - 0.2).abs() < 1e-9, "the left edge stays");
        assert_eq!(guides.x, [0.72]);
        // The safe area's edge, down.
        let (placed, guides) = snapped(
            BOX,
            Grab::Handle(Handle::Top),
            (0.0, -0.16),
            Keys::default(),
            &targets,
            (0.01, 0.01),
        );
        assert!((placed.y - 0.035).abs() < 1e-9, "{placed:?}");
        assert_eq!(guides.y, [0.035]);
    }

    #[test]
    fn the_chosen_boxs_handles_come_before_the_box_on_top() {
        let boxes = [
            Placed::new(0.1, 0.1, 0.8, 0.8),
            Placed::new(0.3, 0.3, 0.2, 0.2),
        ];
        let reach = (0.005, 0.005);
        assert_eq!(
            hit(&boxes, None, (0.35, 0.35), reach),
            Some((1, Grab::Move))
        );
        assert_eq!(hit(&boxes, None, (0.2, 0.2), reach), Some((0, Grab::Move)));
        assert_eq!(hit(&boxes, None, (0.95, 0.95), reach), None);
        assert_eq!(
            hit(&boxes, Some(0), (0.9, 0.5), reach),
            Some((0, Grab::Handle(Handle::Right)))
        );
        assert_eq!(
            hit(&boxes, Some(1), (0.3, 0.3), reach),
            Some((1, Grab::Handle(Handle::TopLeft)))
        );
        for handle in Handle::ALL {
            assert_eq!(Handle::from_number(handle.number()), Some(handle));
            assert_eq!(
                Grab::from_number(handle.number()),
                Some(Grab::Handle(handle))
            );
        }
        assert_eq!(Grab::from_number(8), Some(Grab::Move));
        assert_eq!(Grab::from_number(9), None);
    }
}
