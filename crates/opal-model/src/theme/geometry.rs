//! Rectangles in output pixels, safe areas and colours.

use serde::{Deserialize, Serialize};

/// A width and height in output pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Size {
    /// A size.
    #[must_use]
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }

    /// Width divided by height (1 when the height is zero).
    #[must_use]
    pub fn aspect(self) -> f64 {
        if self.height > 0.0 {
            self.width / self.height
        } else {
            1.0
        }
    }

    /// The shorter side.
    #[must_use]
    pub const fn shorter(self) -> f64 {
        self.width.min(self.height)
    }

    /// The longer side.
    #[must_use]
    pub const fn longer(self) -> f64 {
        self.width.max(self.height)
    }
}

/// A point in output pixels, from the top left.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// Across, from the left.
    pub x: f64,
    /// Down, from the top.
    pub y: f64,
}

/// A rectangle in output pixels: its top-left corner and size. Width and
/// height are never negative.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Rect {
    /// A rectangle.
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// The rectangle covering a canvas of `size`.
    #[must_use]
    pub const fn of_size(size: Size) -> Self {
        Self::new(0.0, 0.0, size.width, size.height)
    }

    /// The size.
    #[must_use]
    pub const fn size(self) -> Size {
        Size::new(self.width, self.height)
    }

    /// The right edge.
    #[must_use]
    pub fn right(self) -> f64 {
        self.x + self.width
    }

    /// The bottom edge.
    #[must_use]
    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    /// The centre.
    #[must_use]
    pub fn centre(self) -> Point {
        Point {
            x: self.x + self.width / 2.0,
            y: self.y + self.height / 2.0,
        }
    }

    /// The part of this rectangle inside `other` (zero-sized, at the
    /// nearest edge, if they do not overlap).
    #[must_use]
    pub fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right()).max(x);
        let bottom = self.bottom().min(other.bottom()).max(y);
        Self::new(x, y, right - x, bottom - y)
    }

    /// Whether `other` lies within this rectangle, allowing `tolerance`
    /// pixels for rounding.
    #[must_use]
    pub fn contains_rect(self, other: Self, tolerance: f64) -> bool {
        other.x >= self.x - tolerance
            && other.y >= self.y - tolerance
            && other.right() <= self.right() + tolerance
            && other.bottom() <= self.bottom() + tolerance
    }

    /// This rectangle with each edge divided by the canvas size, so the
    /// same layout at two resolutions gives the same numbers.
    #[must_use]
    pub fn relative_to(self, canvas: Size) -> Self {
        Self::new(
            self.x / canvas.width,
            self.y / canvas.height,
            self.width / canvas.width,
            self.height / canvas.height,
        )
    }
}

/// The part of an output that is safe to put text and logos on, as insets
/// from each edge. Top and bottom are fractions of the canvas height, left
/// and right of its width, so the same insets suit any resolution.
///
/// Outputs supply their own safe area (a projector that overscans, a TV
/// behind a pulpit, a stream with a logo bug in the corner). Layers whose
/// frame uses `"area": "safe"` are placed inside it.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct SafeArea {
    /// Inset from the top, as a fraction of the canvas height.
    #[serde(default)]
    pub top: f64,
    /// Inset from the right, as a fraction of the canvas width.
    #[serde(default)]
    pub right: f64,
    /// Inset from the bottom, as a fraction of the canvas height.
    #[serde(default)]
    pub bottom: f64,
    /// Inset from the left, as a fraction of the canvas width.
    #[serde(default)]
    pub left: f64,
}

impl SafeArea {
    /// No insets: the whole canvas is safe.
    pub const NONE: Self = Self::uniform(0.0);

    /// Broadcast action safe: 93% of each dimension (SMPTE ST 2046-1).
    pub const ACTION: Self = Self::uniform(0.035);

    /// Broadcast title safe: 90% of each dimension (SMPTE ST 2046-1).
    pub const TITLE: Self = Self::uniform(0.05);

    /// The same inset on every edge.
    #[must_use]
    pub const fn uniform(inset: f64) -> Self {
        Self {
            top: inset,
            right: inset,
            bottom: inset,
            left: inset,
        }
    }

    /// The safe rectangle on a canvas of `canvas` pixels.
    ///
    /// Insets are clamped to 0..=1 (a value that is not a number counts as
    /// 0). If two opposite insets add up to more than the whole side, they
    /// are scaled down in proportion so the safe area is empty rather than
    /// inside out.
    #[must_use]
    pub fn rect(&self, canvas: Size) -> Rect {
        let (left, right) = opposite(self.left, self.right);
        let (top, bottom) = opposite(self.top, self.bottom);
        let x = left * canvas.width;
        let y = top * canvas.height;
        Rect::new(
            x,
            y,
            ((1.0 - left - right) * canvas.width).max(0.0),
            ((1.0 - top - bottom) * canvas.height).max(0.0),
        )
    }

    /// The insets that are the larger of these and `other` on each edge
    /// (an output's own safe area combined with a theme's minimum).
    #[must_use]
    pub const fn max(&self, other: &Self) -> Self {
        Self {
            top: self.top.max(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
            left: self.left.max(other.left),
        }
    }
}

fn clamp_inset(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

fn opposite(a: f64, b: f64) -> (f64, f64) {
    let (a, b) = (clamp_inset(a), clamp_inset(b));
    if a + b > 1.0 {
        (a / (a + b), b / (a + b))
    } else {
        (a, b)
    }
}

/// A colour with straight (not premultiplied) alpha, in sRGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Colour {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha: 0 is transparent, 255 opaque.
    pub a: u8,
}

impl Colour {
    /// Opaque black.
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    /// Opaque white.
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    /// Fully transparent.
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    /// An opaque colour.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Reads `#RRGGBB` or `#RRGGBBAA` (either case).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        if !crate::text::is_colour(text) {
            return None;
        }
        let hex = &text[1..];
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        Some(Self {
            r: byte(0)?,
            g: byte(2)?,
            b: byte(4)?,
            a: if hex.len() == 8 { byte(6)? } else { 255 },
        })
    }
}

impl std::fmt::Display for Colour {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)?;
        if self.a != 255 {
            write!(f, "{:02X}", self.a)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours() {
        assert_eq!(
            Colour::parse("#F5C542"),
            Some(Colour::rgb(0xF5, 0xC5, 0x42))
        );
        assert_eq!(Colour::parse("#00000080").unwrap().a, 0x80);
        assert_eq!(Colour::parse("#00000080").unwrap().to_string(), "#00000080");
        assert_eq!(Colour::parse("red"), None);
    }

    #[test]
    fn safe_areas() {
        let canvas = Size::new(1920.0, 1080.0);
        assert_eq!(SafeArea::NONE.rect(canvas), Rect::of_size(canvas));
        let title = SafeArea::TITLE.rect(canvas);
        assert!((title.x - 96.0).abs() < 1e-9 && (title.y - 54.0).abs() < 1e-9);
        assert!((title.width - 1728.0).abs() < 1e-9 && (title.height - 972.0).abs() < 1e-9);
        // Opposite insets that overlap leave an empty area, not a negative one.
        let squeezed = SafeArea {
            left: 0.75,
            right: 0.75,
            ..SafeArea::NONE
        }
        .rect(canvas);
        assert!(squeezed.width.abs() < 1e-9 && (squeezed.x - 960.0).abs() < 1e-9);
    }
}
