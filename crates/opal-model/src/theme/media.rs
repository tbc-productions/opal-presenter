//! Fitting images and video into a layer's box, keeping the focal point in
//! view.

use super::geometry::{Rect, Size};
use super::layer::{Focus, MediaFit};

/// Which part of the source is drawn, and where.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// The part of the source to draw, in source pixels.
    pub source: Rect,
    /// Where it is drawn, in output pixels.
    pub dest: Rect,
}

/// The largest part of a `source`-sized picture with the aspect ratio
/// `target` (width / height), centred on the focal point as far as the
/// picture's edges allow. This is what `cover` draws: the crop always
/// contains the focal point, and keeps it as near the middle as it can.
#[must_use]
pub fn cover_crop(source: Size, target: f64, focus: &Focus) -> Rect {
    if !(source.width > 0.0 && source.height > 0.0 && target > 0.0 && target.is_finite()) {
        return Rect::of_size(source);
    }
    let (width, height) = if source.aspect() > target {
        (source.height * target, source.height)
    } else {
        (source.width, source.width / target)
    };
    let (fx, fy) = focus.clamped();
    let x = (fx * source.width - width / 2.0).clamp(0.0, source.width - width);
    let y = (fy * source.height - height / 2.0).clamp(0.0, source.height - height);
    Rect::new(x, y, width, height)
}

/// The largest rectangle with the aspect ratio of `source` that fits in
/// `dest`, centred. This is what `contain` draws into.
#[must_use]
pub fn contain_rect(source: Size, dest: Rect) -> Rect {
    if !(source.width > 0.0 && source.height > 0.0) {
        return dest;
    }
    let scale = (dest.width / source.width).min(dest.height / source.height);
    let (width, height) = (source.width * scale, source.height * scale);
    Rect::new(
        dest.x + (dest.width - width) / 2.0,
        dest.y + (dest.height - height) / 2.0,
        width,
        height,
    )
}

/// How to draw a `source`-sized picture into `dest` with `fit`. Unknown
/// fits are drawn as `cover`.
#[must_use]
pub fn place(fit: &MediaFit, source: Size, dest: Rect, focus: &Focus) -> Placement {
    match fit {
        MediaFit::Contain => Placement {
            source: Rect::of_size(source),
            dest: contain_rect(source, dest),
        },
        MediaFit::Stretch => Placement {
            source: Rect::of_size(source),
            dest,
        },
        MediaFit::Cover | MediaFit::Unknown(_) => Placement {
            source: cover_crop(source, dest.size().aspect(), focus),
            dest,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_keeps_the_focal_point() {
        let photo = Size::new(4000.0, 3000.0);
        // A wide crop of a 4:3 photo with the subject near the top.
        let crop = cover_crop(
            photo,
            32.0 / 9.0,
            &Focus {
                x: Some(0.5),
                y: Some(0.1),
                extra: crate::Extra::new(),
            },
        );
        assert!((crop.width - 4000.0).abs() < 1e-9);
        assert!((crop.height - 1125.0).abs() < 1e-9);
        assert!(crop.y.abs() < 1e-9, "clamped to the top edge");
        // Centred by default.
        let centred = cover_crop(photo, 1.0, &Focus::default());
        assert!((centred.x - 500.0).abs() < 1e-9 && centred.y.abs() < 1e-9);
    }

    #[test]
    fn contain_letterboxes() {
        let r = contain_rect(
            Size::new(1600.0, 900.0),
            Rect::new(0.0, 0.0, 1000.0, 1000.0),
        );
        assert!((r.height - 562.5).abs() < 1e-9 && (r.y - 218.75).abs() < 1e-9);
    }
}
