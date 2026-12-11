//! What the shared `BoxEditor` (the theme editor's canvas and the custom
//! slide beside the words) needs from Rust: what is under the pointer,
//! the keys held as `opal-model` reads them, and where a dragged box is,
//! as words. The maths is `opal_model::theme::placement`'s.

use opal_model::theme::placement::{self, Grab, Keys, Placed};
use slint::{ModelRc, VecModel};

use crate::PlacedBox;

/// How near a handle the pointer must be to take it, in pixels of the
/// picture.
const HANDLE_REACH: f64 = 7.0;

/// How near a line a dragged box snaps to it, in pixels of the picture.
pub(super) const SNAP_REACH: f64 = 6.0;

/// `pixels` of the picture (`width` × `height` pixels), as fractions of
/// it, across and down.
pub(super) fn reach(pixels: f64, width: f32, height: f32) -> (f64, f64) {
    (
        pixels / f64::from(width).max(1.0),
        pixels / f64::from(height).max(1.0),
    )
}

pub(super) fn placed(b: &PlacedBox) -> Placed {
    Placed::new(
        f64::from(b.x),
        f64::from(b.y),
        f64::from(b.w),
        f64::from(b.h),
    )
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "fractions of a picture, shown"
)]
pub(super) fn shown(p: Placed) -> PlacedBox {
    PlacedBox {
        x: p.x as f32,
        y: p.y as f32,
        w: p.w as f32,
        h: p.h as f32,
    }
}

/// What the point (`x`, `y`) holds of the box `b`, as `BoxEditor`
/// numbers it: 0 to 7 a handle, 8 the box, -1 nothing.
pub(super) fn grab_at(b: &PlacedBox, (x, y): (f32, f32), (width, height): (f32, f32)) -> i32 {
    placement::hit(
        &[placed(b)],
        Some(0),
        (f64::from(x), f64::from(y)),
        reach(HANDLE_REACH, width, height),
    )
    .map_or(-1, |(_, grab)| grab.number())
}

/// The box among `boxes` (bottom first) under the point, with `chosen`
/// chosen, and what is held of it.
pub(super) fn hit_among(
    boxes: &[Placed],
    chosen: Option<usize>,
    (x, y): (f32, f32),
    (width, height): (f32, f32),
) -> Option<(usize, Grab)> {
    placement::hit(
        boxes,
        chosen,
        (f64::from(x), f64::from(y)),
        reach(HANDLE_REACH, width, height),
    )
}

pub(super) const fn keys(shift: bool, alt: bool, command: bool) -> Keys {
    Keys {
        keep_shape: shift,
        from_centre: alt,
        free: command,
    }
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "fractions of a picture, shown"
)]
pub(super) fn lines(list: &[f64]) -> ModelRc<f32> {
    ModelRc::new(VecModel::from(
        list.iter().map(|v| *v as f32).collect::<Vec<_>>(),
    ))
}

/// A percentage as the readout and the Position fields show it.
pub(super) fn percent(fraction: f64) -> String {
    let value = (fraction * 1000.0).round() / 10.0;
    if (value - value.round()).abs() < 1e-9 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}

/// Where a box is, as the readout beside it says it ("X 17% · Y 19% ·
/// W 66% · H 30%").
pub(super) fn readout(text: &opal_i18n::Localiser, placed: Placed) -> String {
    let [left, top, width, height] = [placed.x, placed.y, placed.w, placed.h].map(percent);
    text.text_with(
        "box-readout",
        &[("x", &left), ("y", &top), ("w", &width), ("h", &height)].map(|(k, v)| (k, v.as_str())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentages_drop_a_needless_point() {
        assert_eq!(percent(0.17), "17");
        assert_eq!(percent(0.175), "17.5");
        assert_eq!(percent(0.0), "0");
    }

    #[test]
    fn the_pointer_takes_a_handle_or_the_box() {
        let b = PlacedBox {
            x: 0.25,
            y: 0.25,
            w: 0.5,
            h: 0.5,
        };
        let size = (400.0, 200.0);
        assert_eq!(grab_at(&b, (0.5, 0.5), size), 8);
        assert_eq!(grab_at(&b, (0.25, 0.25), size), 0);
        assert_eq!(grab_at(&b, (0.75, 0.5), size), 3);
        assert_eq!(grab_at(&b, (0.05, 0.05), size), -1);
    }
}
