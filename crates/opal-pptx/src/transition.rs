//! How a slide comes in during a show, and when it moves on by itself:
//! its `transition` element.

/// The way a slide comes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransitionKind {
    /// At once.
    Cut,
    /// It fades in over the slide before.
    #[default]
    Fade,
    /// The slide before fades to black first.
    ThroughBlack,
    /// The slide before drifts away as it fades, and this one drifts in.
    Reveal,
    /// It pushes the slide before out.
    Push,
    /// It moves in over the slide before.
    Cover,
    /// The slide before moves away from over it.
    Uncover,
    /// An edge sweeps across, uncovering it.
    Wipe,
    /// Two edges sweep from or to the middle.
    Split,
    /// It grows or shrinks into place.
    Zoom,
    /// A circle opens on it.
    Circle,
    /// A diamond opens on it.
    Diamond,
    /// A box opens on it or closes round it.
    Box,
    /// A plus opens on it.
    Plus,
    /// An edge sweeps round like a clock's hand.
    Clock,
    /// Two edges sweep round from the top.
    Wedge,
    /// Several edges sweep round like a wheel's spokes.
    Wheel,
    /// Slats open.
    Blinds,
    /// Squares open in two lots.
    Checkerboard,
    /// Thin bars show a few at a time.
    Bars,
    /// A stepped edge crosses towards a corner.
    Strips,
    /// It comes in as strips from both sides.
    Comb,
    /// It spins in as it grows.
    Newsflash,
    /// It shows through specks.
    Dissolve,
    /// The slide before flashes to white first.
    Flash,
    /// A ripple spreads, leaving it.
    Ripple,
    /// It shows through six-sided cells.
    Honeycomb,
    /// Small shapes turn to it in a wave.
    Glitter,
    /// Its strips come in, or the slide before's leave.
    Shred,
    /// The slide before parts in the middle.
    Window,
    /// The two slides are faces of a cube that turns.
    Cube,
    /// The slide before turns over, with this one on its back.
    Flip,
    /// The slide before's halves swing away like doors.
    Doors,
    /// It pushes the slide before out, with a soft join between them.
    Pan,
    /// The two slides ride a great wheel.
    FerrisWheel,
    /// The slides step back and travel along, as on a conveyor belt.
    Conveyor,
    /// The slides hang side by side on a wall that is walked along.
    Gallery,
    /// The slide before flies past the viewer, or off into the distance.
    FlyThrough,
    /// What the two slides share moves and changes from one to the
    /// other, and the rest fades.
    Morph,
    /// Any other: named in the file by this element.
    Other,
}

/// Which way a transition moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Towards {
    /// Towards the left.
    Left,
    /// Towards the right.
    Right,
    /// Upwards.
    Up,
    /// Downwards.
    Down,
    /// Inwards.
    In,
    /// Outwards.
    Out,
    /// Across.
    Horizontal,
    /// Up and down.
    Vertical,
    /// Towards the top left.
    UpLeft,
    /// Towards the top right.
    UpRight,
    /// Towards the bottom left.
    DownLeft,
    /// Towards the bottom right.
    DownRight,
}

/// A slide's transition: how it comes in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlideTransition {
    /// Which transition.
    pub kind: TransitionKind,
    /// Which way it moves, for those that move.
    pub towards: Option<Towards>,
    /// How long it takes, in seconds.
    pub seconds: f64,
}

/// What a slide's `transition` element says.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Timing {
    /// How the slide comes in; `None` when it has no transition.
    pub transition: Option<SlideTransition>,
    /// The seconds after which the show moves on from it by itself;
    /// `None` when it waits for a click.
    pub advance_after: Option<f64>,
}

/// The way a transition's `dir` says it goes.
fn way(dir: &str) -> Option<Towards> {
    match dir {
        "l" => Some(Towards::Left),
        "r" => Some(Towards::Right),
        "u" => Some(Towards::Up),
        "d" => Some(Towards::Down),
        "in" => Some(Towards::In),
        "out" => Some(Towards::Out),
        "horz" => Some(Towards::Horizontal),
        "vert" => Some(Towards::Vertical),
        "lu" => Some(Towards::UpLeft),
        "ru" => Some(Towards::UpRight),
        "ld" => Some(Towards::DownLeft),
        "rd" => Some(Towards::DownRight),
        _ => None,
    }
}

/// The newest transitions are named by an attribute. Those with a like
/// among Opal's play as it.
fn named(name: Option<&str>) -> TransitionKind {
    match name {
        Some("curtains" | "drape") => TransitionKind::Window,
        Some("wind") => TransitionKind::Wipe,
        Some("peelOff" | "pageCurlSingle" | "pageCurlDouble") => TransitionKind::Uncover,
        Some("fallOver") => TransitionKind::Flip,
        _ => TransitionKind::Other,
    }
}

/// The timing of the slide whose XML is `slide`.
pub(crate) fn read(slide: &roxmltree::Document<'_>) -> Timing {
    // A newer transition comes as a choice with an older one to fall back
    // on: the first is the one meant.
    let Some(element) = slide
        .descendants()
        .find(|node| node.has_tag_name("transition"))
    else {
        return Timing::default();
    };
    let advance_after = element
        .attribute("advTm")
        .and_then(|ms| ms.parse::<f64>().ok())
        .filter(|ms| ms.is_finite() && *ms >= 0.0)
        .map(|ms| ms / 1000.0);
    // Its length in milliseconds where the file gives one, else by its
    // named speed.
    let seconds = element
        .attributes()
        .find(|attribute| attribute.name() == "dur")
        .and_then(|dur| dur.value().parse::<f64>().ok())
        .filter(|ms| ms.is_finite() && *ms >= 0.0)
        .map_or_else(
            || match element.attribute("spd") {
                Some("slow") => 1.0,
                Some("med") => 0.75,
                _ => 0.5,
            },
            |ms| ms / 1000.0,
        );
    let transition = element
        .children()
        .find(roxmltree::Node::is_element)
        .map(|effect| {
            let towards = effect.attribute("dir").and_then(way);
            let kind = match effect.tag_name().name() {
                "cut" => TransitionKind::Cut,
                "morph" => TransitionKind::Morph,
                "fade" | "reveal" if matches!(effect.attribute("thruBlk"), Some("1" | "true")) => {
                    TransitionKind::ThroughBlack
                }
                "fade" => TransitionKind::Fade,
                // Reveal fades the slide before away as it drifts off.
                "reveal" => TransitionKind::Reveal,
                "push" => TransitionKind::Push,
                "pan" => TransitionKind::Pan,
                "ferris" => TransitionKind::FerrisWheel,
                "conveyor" => TransitionKind::Conveyor,
                "gallery" => TransitionKind::Gallery,
                "flythrough" => TransitionKind::FlyThrough,
                "cover" => TransitionKind::Cover,
                "pull" => TransitionKind::Uncover,
                "wipe" => TransitionKind::Wipe,
                "split" => TransitionKind::Split,
                "warp" => TransitionKind::Zoom,
                "circle" => TransitionKind::Circle,
                "diamond" => TransitionKind::Diamond,
                // PowerPoint's Box is written as a zoom.
                "zoom" => TransitionKind::Box,
                "plus" => TransitionKind::Plus,
                "wheel" if effect.attribute("spokes") == Some("1") => TransitionKind::Clock,
                "wheel" | "wheelReverse" => TransitionKind::Wheel,
                "wedge" => TransitionKind::Wedge,
                "blinds" => TransitionKind::Blinds,
                "checker" => TransitionKind::Checkerboard,
                "randomBar" => TransitionKind::Bars,
                "strips" => TransitionKind::Strips,
                "comb" => TransitionKind::Comb,
                "newsflash" => TransitionKind::Newsflash,
                "dissolve" => TransitionKind::Dissolve,
                "flash" => TransitionKind::Flash,
                "ripple" => TransitionKind::Ripple,
                "honeycomb" => TransitionKind::Honeycomb,
                "glitter" => TransitionKind::Glitter,
                "shred" => TransitionKind::Shred,
                "window" => TransitionKind::Window,
                // Cube, Rotate, Box and Orbit are all a prism.
                "prism" => TransitionKind::Cube,
                "flip" | "switch" => TransitionKind::Flip,
                "doors" => TransitionKind::Doors,
                "prstTrans" => named(effect.attribute("prst")),
                _ => TransitionKind::Other,
            };
            // Left to itself a stepped edge crosses to the top left.
            let towards = match kind {
                TransitionKind::Strips => towards.or(Some(Towards::UpLeft)),
                // Curtains part sideways, along an upright line.
                TransitionKind::Window if effect.has_tag_name("prstTrans") => {
                    Some(Towards::Vertical)
                }
                _ => towards,
            };
            SlideTransition {
                kind,
                towards,
                seconds: if kind == TransitionKind::Cut {
                    0.0
                } else {
                    seconds
                },
            }
        });
    Timing {
        transition,
        advance_after,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" xmlns:p15="http://schemas.microsoft.com/office/powerpoint/2012/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#;

    fn timing(inner: &str) -> Timing {
        let xml = format!("<p:sld {NS}><p:cSld/>{inner}</p:sld>");
        read(&roxmltree::Document::parse(&xml).unwrap())
    }

    #[test]
    fn a_slide_without_a_transition_cuts_and_waits() {
        assert_eq!(timing(""), Timing::default());
    }

    #[test]
    fn reads_the_kind_the_way_and_the_length() {
        let push = timing(r#"<p:transition spd="slow"><p:push dir="u"/></p:transition>"#);
        assert_eq!(
            push.transition,
            Some(SlideTransition {
                kind: TransitionKind::Push,
                towards: Some(Towards::Up),
                seconds: 1.0,
            })
        );
        assert_eq!(push.advance_after, None);
        let black = timing(
            r#"<p:transition p14:dur="700" advTm="4500"><p:fade thruBlk="1"/></p:transition>"#,
        );
        assert_eq!(
            black.transition,
            Some(SlideTransition {
                kind: TransitionKind::ThroughBlack,
                towards: None,
                seconds: 0.7,
            })
        );
        assert_eq!(black.advance_after, Some(4.5));
        let cut = timing(r#"<p:transition spd="slow"><p:cut/></p:transition>"#);
        assert_eq!(cut.transition.unwrap().seconds, 0.0);
    }

    #[test]
    fn reads_the_shapes_slats_and_strips() {
        let kind = |inner: &str| {
            let read = timing(&format!("<p:transition>{inner}</p:transition>"))
                .transition
                .unwrap();
            (read.kind, read.towards)
        };
        assert_eq!(kind("<p:circle/>"), (TransitionKind::Circle, None));
        // The newest, named by an attribute.
        assert_eq!(
            kind(r#"<p15:prstTrans prst="curtains"/>"#),
            (TransitionKind::Window, Some(Towards::Vertical))
        );
        assert_eq!(
            kind(r#"<p15:prstTrans prst="pageCurlDouble"/>"#),
            (TransitionKind::Uncover, None)
        );
        assert_eq!(
            kind(r#"<p15:prstTrans prst="origami"/>"#),
            (TransitionKind::Other, None)
        );
        // The ones that turn the slide through space.
        assert_eq!(
            kind(r#"<p14:prism dir="r" isContent="1"/>"#),
            (TransitionKind::Cube, Some(Towards::Right))
        );
        assert_eq!(
            kind(r#"<p14:flip dir="l"/>"#),
            (TransitionKind::Flip, Some(Towards::Left))
        );
        assert_eq!(
            kind(r#"<p14:doors dir="vert"/>"#),
            (TransitionKind::Doors, Some(Towards::Vertical))
        );
        assert_eq!(
            kind(r#"<p:zoom dir="in"/>"#),
            (TransitionKind::Box, Some(Towards::In))
        );
        assert_eq!(
            kind(r#"<p:wheel spokes="1"/>"#),
            (TransitionKind::Clock, None)
        );
        assert_eq!(
            kind(r#"<p:wheel spokes="8"/>"#),
            (TransitionKind::Wheel, None)
        );
        assert_eq!(
            kind(r#"<p:blinds dir="vert"/>"#),
            (TransitionKind::Blinds, Some(Towards::Vertical))
        );
        assert_eq!(
            kind("<p:strips/>"),
            (TransitionKind::Strips, Some(Towards::UpLeft))
        );
        assert_eq!(
            kind(r#"<p:strips dir="rd"/>"#),
            (TransitionKind::Strips, Some(Towards::DownRight))
        );
        assert_eq!(kind("<p:dissolve/>"), (TransitionKind::Dissolve, None));
        // The ones that go through space, each the way the file says.
        assert_eq!(
            kind(r#"<p14:pan dir="u"/>"#),
            (TransitionKind::Pan, Some(Towards::Up))
        );
        assert_eq!(
            kind(r#"<p14:ferris dir="r"/>"#),
            (TransitionKind::FerrisWheel, Some(Towards::Right))
        );
        assert_eq!(
            kind(r#"<p14:conveyor dir="l"/>"#),
            (TransitionKind::Conveyor, Some(Towards::Left))
        );
        assert_eq!(kind("<p14:gallery/>"), (TransitionKind::Gallery, None));
        assert_eq!(
            kind(r#"<p14:flythrough dir="out"/>"#),
            (TransitionKind::FlyThrough, Some(Towards::Out))
        );
        // Reveal drifts the way the file says; through black, it is that.
        assert_eq!(
            kind(r#"<p14:reveal dir="r"/>"#),
            (TransitionKind::Reveal, Some(Towards::Right))
        );
        assert_eq!(kind("<p14:reveal/>"), (TransitionKind::Reveal, None));
        assert_eq!(
            kind(r#"<p14:reveal thruBlk="1"/>"#).0,
            TransitionKind::ThroughBlack
        );
        assert_eq!(
            kind(r#"<p14:glitter pattern="hexagon" dir="r"/>"#),
            (TransitionKind::Glitter, Some(Towards::Right))
        );
        assert_eq!(
            kind(r#"<p14:warp dir="out"/>"#),
            (TransitionKind::Zoom, Some(Towards::Out))
        );
    }

    #[test]
    fn a_newer_transition_is_read_before_its_fallback() {
        let both = timing(
            r#"<mc:AlternateContent><mc:Choice Requires="p14"><p:transition spd="slow" p14:dur="2000"><p14:prism/></p:transition></mc:Choice><mc:Fallback><p:transition spd="slow"><p:fade/></p:transition></mc:Fallback></mc:AlternateContent>"#,
        );
        assert_eq!(
            both.transition,
            Some(SlideTransition {
                kind: TransitionKind::Cube,
                towards: None,
                seconds: 2.0,
            })
        );
    }

    #[test]
    fn a_time_alone_moves_on_with_no_transition() {
        let timed = timing(r#"<p:transition advTm="0"/>"#);
        assert_eq!(timed.transition, None);
        assert_eq!(timed.advance_after, Some(0.0));
    }
}
