//! An output in an ordinary window (rehearsing, or on the operator's own
//! screen) has no title bar or frame: it shows only the slides. The
//! operator moves it by dragging it anywhere, and sizes it by dragging its
//! edges and corners. Escape hides it (see the app's output events).

use opal_ui::wgpu_bridge::winit::dpi::{PhysicalPosition, PhysicalSize};
use opal_ui::wgpu_bridge::winit::window::{CursorIcon, ResizeDirection};

/// How far in from the window's edge the pointer sizes it rather than
/// moving it, in logical pixels.
const GRIP: f64 = 8.0;

/// Which edge or corner of a window `size` big the pointer at `position`
/// is over, at `scale`; `None` in the middle.
pub(crate) fn edge(
    position: PhysicalPosition<f64>,
    size: PhysicalSize<u32>,
    scale: f64,
) -> Option<ResizeDirection> {
    let grip = GRIP * scale;
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    let left = position.x < grip;
    let right = position.x >= width - grip;
    let top = position.y < grip;
    let bottom = position.y >= height - grip;
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (_, true, true, _) => ResizeDirection::NorthEast,
        (true, _, _, true) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        (true, ..) => ResizeDirection::West,
        (_, true, ..) => ResizeDirection::East,
        (_, _, true, _) => ResizeDirection::North,
        (_, _, _, true) => ResizeDirection::South,
        _ => return None,
    })
}

/// The pointer's shape over `edge`: arrows for sizing, the usual arrow in
/// the middle.
pub(crate) fn cursor(edge: Option<ResizeDirection>) -> CursorIcon {
    match edge {
        Some(ResizeDirection::North | ResizeDirection::South) => CursorIcon::NsResize,
        Some(ResizeDirection::East | ResizeDirection::West) => CursorIcon::EwResize,
        Some(ResizeDirection::NorthWest | ResizeDirection::SouthEast) => CursorIcon::NwseResize,
        Some(ResizeDirection::NorthEast | ResizeDirection::SouthWest) => CursorIcon::NeswResize,
        None => CursorIcon::Default,
    }
}

#[cfg(test)]
mod tests {
    use super::{PhysicalPosition, PhysicalSize, ResizeDirection, edge};

    fn at(x: f64, y: f64) -> Option<ResizeDirection> {
        edge(
            PhysicalPosition::new(x, y),
            PhysicalSize::new(800, 450),
            2.0,
        )
    }

    #[test]
    fn the_middle_moves_the_window() {
        assert_eq!(at(400.0, 225.0), None);
        // Just past the grip, which is 16 pixels at 200 %.
        assert_eq!(at(16.0, 16.0), None);
    }

    #[test]
    fn edges_and_corners_size_it() {
        assert_eq!(at(2.0, 225.0), Some(ResizeDirection::West));
        assert_eq!(at(799.0, 225.0), Some(ResizeDirection::East));
        assert_eq!(at(400.0, 0.0), Some(ResizeDirection::North));
        assert_eq!(at(400.0, 440.0), Some(ResizeDirection::South));
        assert_eq!(at(3.0, 3.0), Some(ResizeDirection::NorthWest));
        assert_eq!(at(795.0, 445.0), Some(ResizeDirection::SouthEast));
        assert_eq!(at(795.0, 4.0), Some(ResizeDirection::NorthEast));
        assert_eq!(at(4.0, 445.0), Some(ResizeDirection::SouthWest));
    }
}
