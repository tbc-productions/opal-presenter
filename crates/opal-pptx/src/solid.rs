//! A shape made solid: turned in space by its camera, given depth
//! behind it, and its edge raised in a bevel.

use roxmltree::Node;

use crate::colour::{Palette, Rgba};
use crate::drawing::{child, number};

/// How a shape is made solid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solid {
    /// How it is turned, in degrees: tipped about the line across it,
    /// swung about the line up it, then spun where it stands as seen,
    /// anticlockwise. `None` when it faces the front.
    pub turn: Option<[f64; 3]>,
    /// For a shape that faces the front with its depth showing to one
    /// side: which way the depth shows, across and down, each from -1
    /// to 1.
    pub slant: Option<(f64, f64)>,
    /// How deep it is behind its face: 0 for none.
    pub depth: f64,
    /// The colour of its depth, when the file gives one.
    pub side: Option<Rgba>,
    /// How wide the raised edge of its face is: 0 for none.
    pub bevel: f64,
    /// Where its light comes from, across and down, each -1, 0 or 1.
    pub light: (f64, f64),
    /// How wide its camera sees, in degrees: nearer parts look larger,
    /// more so the wider it is. 0 for a camera far away, which shows
    /// every part at one size.
    pub view: f64,
}

/// How wide one of PowerPoint's perspective cameras sees when the file
/// doesn't say.
const VIEW: f64 = 45.0;

/// The bevel's width when the file gives none: six points.
const BEVEL: f64 = 76_200.0;

impl Solid {
    /// What a shape's properties say of it as a solid: `None` when it is
    /// flat and faces the front.
    pub(crate) fn read(properties: Node<'_, '_>, palette: &Palette) -> Option<Self> {
        let scene = child(properties, "scene3d");
        let body = child(properties, "sp3d");
        let camera = scene.and_then(|scene| child(scene, "camera"));
        let preset = camera.and_then(|camera| camera.attribute("prst"));
        let angle = |node: Node<'_, '_>, name: &str| number(node, name).map(|n| n / 60_000.0);
        let said = camera
            .and_then(|camera| child(camera, "rot"))
            .and_then(|turn| {
                Some([
                    angle(turn, "lat")?,
                    angle(turn, "lon")?,
                    angle(turn, "rev")?,
                ])
            });
        let turn = said
            .or_else(|| preset.and_then(camera_turn))
            .filter(|turn| turn.iter().any(|part| part.rem_euclid(360.0) > 1e-6));
        let depth = body
            .and_then(|body| number(body, "extrusionH"))
            .unwrap_or(0.0);
        let bevel = body
            .and_then(|body| child(body, "bevelT"))
            .map_or(0.0, |bevel| number(bevel, "w").unwrap_or(BEVEL));
        let light = scene
            .and_then(|scene| child(scene, "lightRig"))
            .and_then(|rig| rig.attribute("dir"))
            .map_or((0.0, -1.0), |from| {
                let across = match from {
                    "tl" | "l" | "bl" => -1.0,
                    "tr" | "r" | "br" => 1.0,
                    _ => 0.0,
                };
                let down = match from {
                    "tl" | "t" | "tr" => -1.0,
                    "bl" | "b" | "br" => 1.0,
                    _ => 0.0,
                };
                (across, down)
            });
        let view = camera
            .and_then(|camera| angle(camera, "fov"))
            .or_else(|| {
                preset
                    .filter(|preset| preset.starts_with("perspective"))
                    .map(|_| VIEW)
            })
            .filter(|view| view.is_finite())
            .map_or(0.0, |view| view.clamp(0.0, 120.0));
        let solid = Self {
            view,
            turn,
            slant: preset.and_then(slant).filter(|_| said.is_none()),
            depth: depth.max(0.0),
            side: body
                .and_then(|body| child(body, "extrusionClr"))
                .and_then(|colour| palette.colour(colour)),
            bevel: bevel.max(0.0),
            light,
        };
        (solid.turn.is_some() || solid.depth > 0.0 || solid.bevel > 0.0).then_some(solid)
    }

    /// Where the shape's own across, down and towards-the-viewer
    /// directions point as seen, each across and down the slide: seen
    /// from far away, so nearer parts look no larger.
    #[must_use]
    pub fn seen(&self) -> [(f64, f64); 3] {
        let [tip, swing, round] = self.turn.unwrap_or_default().map(f64::to_radians);
        let turned = |(x, y): (f64, f64)| {
            // Anticlockwise as seen, with down the slide counted up.
            let (rise, run) = (-round).sin_cos();
            (x * run - y * rise, x * rise + y * run)
        };
        [
            turned((swing.cos(), swing.sin() * tip.sin())),
            turned((0.0, tip.cos())),
            turned((-swing.sin(), swing.cos() * tip.sin())),
        ]
    }

    /// Where a point of the shape is seen, across and down from the
    /// shape's middle: the point is `across` and `down` from the middle
    /// on the slide before the camera turns it, and `out` in front of
    /// its face (behind it when negative). `reach` is how far the shape
    /// reaches from its middle, which sets how near the camera stands.
    #[must_use]
    pub fn place(&self, (across, down, out): (f64, f64, f64), reach: f64) -> (f64, f64) {
        if let Some((slant_across, slant_down)) = self.slant.filter(|_| self.turn.is_none()) {
            let long = slant_across.hypot(slant_down).max(1e-9);
            // Slanted depth shows at three tenths of its length.
            let far = -out * 0.3;
            return (
                across + far * slant_across / long,
                down + far * slant_down / long,
            );
        }
        let [x, y, z] = self.seen();
        let flat = (
            across * x.0 + down * y.0 + out * z.0,
            across * x.1 + down * y.1 + out * z.1,
        );
        if self.view <= 0.0 || reach <= 0.0 {
            return flat;
        }
        // How far towards the camera the point is: the third part of each
        // direction, at right angles to the two that are seen.
        let near = across * (y.0 * z.1 - z.0 * y.1)
            + down * (z.0 * x.1 - x.0 * z.1)
            + out * (x.0 * y.1 - y.0 * x.1);
        let away = reach / (self.view / 2.0).to_radians().tan();
        let grown = away / (away - near).max(away * 0.2);
        (flat.0 * grown, flat.1 * grown)
    }

    /// How far, across and down the slide, the back of its depth is seen
    /// from its face.
    #[must_use]
    pub fn back(&self) -> (f64, f64) {
        if let Some((across, down)) = self.slant.filter(|_| self.turn.is_none()) {
            let long = across.hypot(down).max(1e-9);
            // Slanted depth shows at three tenths of its length.
            return (
                self.depth * 0.3 * across / long,
                self.depth * 0.3 * down / long,
            );
        }
        let (across, down) = self.seen()[2];
        (-self.depth * across, -self.depth * down)
    }
}

/// Which way a camera that looks from the front shows a shape's depth:
/// across and down.
fn slant(preset: &str) -> Option<(f64, f64)> {
    let side = preset
        .strip_prefix("oblique")
        .or_else(|| preset.strip_prefix("legacyOblique"))
        .or_else(|| preset.strip_prefix("legacyPerspective"))?;
    Some(match side {
        "TopLeft" => (-1.0, -1.0),
        "Top" => (0.0, -1.0),
        "TopRight" => (1.0, -1.0),
        "Left" => (-1.0, 0.0),
        "Right" => (1.0, 0.0),
        "BottomLeft" => (-1.0, 1.0),
        "Bottom" => (0.0, 1.0),
        "BottomRight" => (1.0, 1.0),
        _ => return None,
    })
}

/// How one of PowerPoint's cameras turns what it looks at, in degrees:
/// tip, swing and spin.
fn camera_turn(preset: &str) -> Option<[f64; 3]> {
    Some(match preset {
        "isometricBottomDown" => [35.4, 314.7, 299.8],
        "isometricBottomUp" => [35.4, 45.3, 60.2],
        "isometricLeftDown" => [35.0, 45.0, 0.0],
        "isometricLeftUp" => [325.0, 45.0, 0.0],
        "isometricOffAxis1Left" => [18.0, 64.0, 0.0],
        "isometricOffAxis1Right" => [18.0, 334.0, 0.0],
        "isometricOffAxis1Top" => [301.3, 306.5, 57.6],
        "isometricOffAxis2Left" => [18.0, 26.0, 0.0],
        "isometricOffAxis2Right" => [18.0, 296.0, 0.0],
        "isometricOffAxis2Top" => [301.3, 53.5, 302.4],
        "isometricOffAxis3Bottom" => [58.7, 306.5, 302.4],
        "isometricOffAxis3Left" => [342.0, 64.0, 0.0],
        "isometricOffAxis3Right" => [342.0, 334.0, 0.0],
        "isometricOffAxis4Bottom" => [58.7, 53.5, 57.6],
        "isometricOffAxis4Left" => [342.0, 26.0, 0.0],
        "isometricOffAxis4Right" => [342.0, 296.0, 0.0],
        "isometricRightDown" => [325.0, 315.0, 0.0],
        "isometricRightUp" => [35.0, 315.0, 0.0],
        "isometricTopDown" => [324.6, 45.3, 299.8],
        "isometricTopUp" => [324.6, 314.7, 60.2],
        "perspectiveAbove" => [340.0, 0.0, 0.0],
        "perspectiveAboveLeftFacing" => [39.3, 14.3, 341.1],
        "perspectiveAboveRightFacing" => [39.3, 345.7, 18.9],
        "perspectiveBelow" => [20.0, 0.0, 0.0],
        "perspectiveContrastingLeftFacing" => [10.4, 43.9, 356.4],
        "perspectiveContrastingRightFacing" => [10.4, 316.1, 3.6],
        "perspectiveHeroicExtremeLeftFacing" => [8.1, 34.5, 357.1],
        "perspectiveHeroicExtremeRightFacing" => [8.1, 325.5, 2.9],
        "perspectiveHeroicLeftFacing" => [349.0, 14.3, 2.6],
        "perspectiveHeroicRightFacing" => [349.0, 345.7, 357.4],
        "perspectiveLeft" => [0.0, 20.0, 0.0],
        "perspectiveRelaxed" => [309.6, 0.0, 0.0],
        "perspectiveRelaxedModerately" => [324.8, 0.0, 0.0],
        "perspectiveRight" => [0.0, 340.0, 0.0],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(inside: &str) -> Option<Solid> {
        let xml = format!(
            r#"<p:spPr xmlns:p="p" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{inside}</p:spPr>"#
        );
        let document = roxmltree::Document::parse(&xml).unwrap();
        Solid::read(document.root_element(), &Palette::default())
    }

    fn near(found: (f64, f64), wanted: (f64, f64)) {
        assert!(
            (found.0 - wanted.0).abs() < 0.01 && (found.1 - wanted.1).abs() < 0.01,
            "{found:?} is not {wanted:?}"
        );
    }

    #[test]
    fn a_flat_shape_facing_the_front_is_not_solid() {
        assert_eq!(read(""), None);
        let front = r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d/>"#;
        assert_eq!(read(front), None);
    }

    #[test]
    fn a_bevel_and_depth_are_read_with_their_light() {
        let solid = read(
            r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="tl"/></a:scene3d>
            <a:sp3d extrusionH="254000"><a:bevelT w="127000" h="63500"/><a:extrusionClr><a:srgbClr val="102030"/></a:extrusionClr></a:sp3d>"#,
        )
        .unwrap();
        assert!((solid.bevel - 127_000.0).abs() < 1e-9 && (solid.depth - 254_000.0).abs() < 1e-9);
        assert_eq!(solid.side, Some([0x10, 0x20, 0x30, 255]));
        assert_eq!((solid.turn, solid.light), (None, (-1.0, -1.0)));
        // Facing the front, its depth is straight behind it.
        near(solid.back(), (0.0, 0.0));
        // A bevel with no width said is six points wide.
        let plain = read("<a:sp3d><a:bevelT/></a:sp3d>").unwrap();
        assert!((plain.bevel - 76_200.0).abs() < 1e-9 && plain.light == (0.0, -1.0));
    }

    #[test]
    fn a_camera_turns_the_shape() {
        // The left side of a cube: uprights stay upright and shorter,
        // and its top edge runs down to the right at thirty degrees.
        let left = read(r#"<a:scene3d><a:camera prst="isometricLeftDown"/></a:scene3d>"#).unwrap();
        let [across, down, _] = left.seen();
        near(across, (0.707, 0.406));
        near(down, (0.0, 0.819));
        // The top of a cube: both edges at thirty degrees, the first
        // running up to the right.
        let top = read(r#"<a:scene3d><a:camera prst="isometricTopUp"/></a:scene3d>"#).unwrap();
        let [across, down, _] = top.seen();
        near(across, (0.707, -0.407));
        near(down, (0.707, 0.405));
        // The file's own turn wins over the camera's.
        let own = read(
            r#"<a:scene3d><a:camera prst="isometricTopUp"><a:rot lat="0" lon="3600000" rev="0"/></a:camera></a:scene3d>"#,
        )
        .unwrap();
        assert_eq!(own.turn, Some([0.0, 60.0, 0.0]));
        near(own.seen()[0], (0.5, 0.0));
        // Its depth goes back from the side that faces away.
        let deep = read(
            r#"<a:scene3d><a:camera prst="isometricLeftDown"/></a:scene3d><a:sp3d extrusionH="100000"/>"#,
        )
        .unwrap();
        near(deep.back(), (70_710.68, -40_557.98));
    }

    #[test]
    fn a_perspective_camera_shows_nearer_parts_larger() {
        // Swung so its right side comes forward: that side is seen
        // further out, and taller, than the left.
        let swung = read(
            r#"<a:scene3d><a:camera prst="perspectiveFront" fov="3600000"><a:rot lat="0" lon="2700000" rev="0"/></a:camera></a:scene3d>"#,
        )
        .unwrap();
        assert!((swung.view - 60.0).abs() < 1e-9);
        let (right, top_right) = swung.place((100.0, -50.0, 0.0), 100.0);
        let (left, top_left) = swung.place((-100.0, -50.0, 0.0), 100.0);
        assert!(right > -left + 1.0, "{right} {left}");
        assert!(top_right < top_left - 1.0, "{top_right} {top_left}");
        // The middle stays put, and what is behind the face is smaller.
        near(swung.place((0.0, 0.0, 0.0), 100.0), (0.0, 0.0));
        let behind = swung.place((0.0, -50.0, -40.0), 100.0).1;
        assert!(behind > -50.0 && behind < 0.0);
        // A perspective camera that gives no width has the usual one,
        // and another kind of camera sees from far away.
        let usual = read(r#"<a:scene3d><a:camera prst="perspectiveLeft"/></a:scene3d>"#).unwrap();
        assert!((usual.view - 45.0).abs() < 1e-9);
        let far = read(r#"<a:scene3d><a:camera prst="isometricLeftDown"/></a:scene3d>"#).unwrap();
        assert!(far.view.abs() < 1e-9);
        let [across, down, _] = far.seen();
        near(far.place((1.0, 0.0, 0.0), 100.0), across);
        near(far.place((0.0, 1.0, 0.0), 100.0), down);
        // From the front, depth shows to one side as before.
        let slanted = read(
            r#"<a:scene3d><a:camera prst="obliqueTopRight"/></a:scene3d><a:sp3d extrusionH="100"/>"#,
        )
        .unwrap();
        near(slanted.place((0.0, 0.0, -100.0), 100.0), slanted.back());
    }

    #[test]
    fn a_camera_from_the_front_shows_depth_to_one_side() {
        let slanted = read(
            r#"<a:scene3d><a:camera prst="obliqueTopRight"/></a:scene3d><a:sp3d extrusionH="100000"/>"#,
        )
        .unwrap();
        assert_eq!(slanted.turn, None);
        near(slanted.back(), (21_213.2, -21_213.2));
    }
}
